pub(super) use crate::digest::file_hash as sha256;
use std::{
    fs,
    future::Future,
    io::{self, Read, Write},
    os::{
        fd::AsRawFd,
        unix::{
            fs::{OpenOptionsExt, PermissionsExt},
            process::ExitStatusExt,
        },
    },
    path::Path,
    process::{ExitStatus, Stdio},
    time::Duration,
};
use tokio::{
    process::Command,
    signal::unix::{SignalKind, signal},
};

/// Ends the verb with this exit code, after `message` (if any) went to standard error.
pub(super) struct Stop {
    pub(super) message: String,
    pub(super) code: i32,
}
pub(super) type Step<T> = Result<T, Stop>;

impl Stop {
    pub(super) fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: 1,
        }
    }
    /// The tool that failed has already said why.
    pub(super) fn silent(code: i32) -> Self {
        Self {
            message: String::new(),
            code,
        }
    }
}
impl From<io::Error> for Stop {
    fn from(error: io::Error) -> Self {
        Self::new(error.to_string())
    }
}

pub(super) fn umask_private() {
    unsafe {
        libc::umask(0o077);
    }
}

/// A tool found through `path`, or through the inherited PATH when there is none.
pub(super) fn tool(name: &str, args: &[&str], path: Option<&str>) -> Command {
    let mut command = Command::new(name);
    command.args(args).kill_on_drop(true);
    if let Some(path) = path {
        command.env("PATH", path).env("LC_ALL", "C");
    }
    command
}

fn exit_code(status: ExitStatus) -> i32 {
    status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or(0))
}

/// The exit code of a tool. One that ran out of time is killed and reported as 124,
/// which is what timeout(1) answers.
pub(super) async fn code(mut command: Command, limit: Option<Duration>) -> Step<i32> {
    let mut child = command.spawn()?;
    let status = match limit {
        Some(limit) => match tokio::time::timeout(limit, child.wait()).await {
            Ok(status) => status?,
            Err(_) => {
                child.kill().await.ok();
                return Ok(124);
            }
        },
        None => child.wait().await?,
    };
    Ok(exit_code(status))
}

/// Ends the verb with the exit code of a tool that failed.
pub(super) async fn succeed(command: Command, limit: Option<Duration>) -> Step<()> {
    match code(command, limit).await? {
        0 => Ok(()),
        failed => Err(Stop::silent(failed)),
    }
}

/// What a tool printed, without the line ends at its end. Its errors are not captured.
pub(super) async fn printed(mut command: Command) -> Step<String> {
    command.stdout(Stdio::piped());
    let output = command.spawn()?.wait_with_output().await?;
    if !output.status.success() {
        return Err(Stop::silent(exit_code(output.status)));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .trim_end_matches('\n')
        .to_owned())
}

/// The maximum compressed size both Sentinel receivers accept.
pub(super) const MAX_BYTES: u64 = 32 * 1024 * 1024;

/// Use each sender's own SSH identity and trust store. Bound the transfer
/// independently of PVE's much longer host backup deadline.
pub(super) async fn send(
    mut ssh: Command,
    archive: &Path,
    account: &str,
    checksum: &str,
) -> Step<()> {
    let input = fs::File::open(archive)?;
    if input.metadata()?.len() > MAX_BYTES {
        return Err(Stop::new("Archive exceeds Sentinel's 32 MiB limit."));
    }
    ssh.args([
        "-o",
        "IdentitiesOnly=yes",
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=yes",
        "-o",
        "HostKeyAlgorithms=ssh-ed25519",
        "-o",
        "ConnectTimeout=10",
        "-o",
        "ServerAliveInterval=15",
        "-o",
        "ServerAliveCountMax=3",
    ])
    .arg(format!("{account}@10.77.10.12"))
    .arg(format!("receive {checksum}"))
    .stdin(Stdio::from(input));
    match code(ssh, Some(Duration::from_secs(180))).await {
        Ok(0) => Ok(()),
        Ok(124) => Err(Stop::new("Recovery transfer timed out.")),
        Ok(status) => Err(Stop::new(format!("SSH exited with status {status}."))),
        Err(error) => Err(Stop::new(format!("SSH transfer failed: {}", error.message))),
    }
}

/// Lists a compressed archive without extracting it.
pub(super) fn listing(archive: &Path, path: Option<&str>, quiet: bool) -> Command {
    let mut command = tool("tar", &["-tzf"], path);
    command.arg(archive).stdout(Stdio::null());
    if quiet {
        command.stderr(Stdio::null());
    }
    command
}

/// The lock file once this process holds it, or nothing while another process does.
pub(super) fn lock(path: &Path) -> io::Result<Option<fs::File>> {
    let file = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .mode(0o600)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
        return Ok(Some(file));
    }
    let error = io::Error::last_os_error();
    if error.kind() == io::ErrorKind::WouldBlock {
        return Ok(None);
    }
    Err(error)
}

/// A directory only root can enter, as `install -d -o root -g root -m 700` leaves it.
pub(super) fn root_directory(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    std::os::unix::fs::chown(path, Some(0), Some(0))?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}

/// Writes the file system that holds `path` to disk.
pub(super) fn sync_filesystem(path: &Path) -> io::Result<()> {
    let file = fs::File::open(path)?;
    if unsafe { libc::syncfs(file.as_raw_fd()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Copies at most `limit` bytes of standard input into `file`. False when that took
/// longer than `time`.
pub(super) async fn receive(file: fs::File, limit: u64, time: Duration) -> Step<bool> {
    let copy = tokio::task::spawn_blocking(move || {
        // Not `io::copy`: it splices a pipe into the file, and the kernel then keeps the
        // file locked while it waits for input, which blocks removing the file.
        let mut file = file;
        let mut input = io::stdin().lock().take(limit);
        let mut buffer = vec![0; 64 * 1024];
        loop {
            match input.read(&mut buffer) {
                Ok(0) => return Ok(()),
                Ok(len) => file.write_all(&buffer[..len])?,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
    });
    match tokio::time::timeout(time, copy).await {
        Ok(joined) => {
            joined.map_err(|error| Stop::new(error.to_string()))??;
            Ok(true)
        }
        Err(_) => Ok(false),
    }
}

/// Runs a job that keeps a temporary file. A hangup, an interrupt or a request to stop
/// drops the job, which removes the file and kills the tool it waits for, and then ends
/// the verb with the code a shell reports for that signal.
pub(super) async fn interruptible(job: impl Future<Output = Step<()>>) -> Step<()> {
    let mut hangup = signal(SignalKind::hangup())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    tokio::select! {
        outcome = job => outcome,
        _ = hangup.recv() => Err(Stop::silent(129)),
        _ = interrupt.recv() => Err(Stop::silent(130)),
        _ = terminate.recv() => Err(Stop::silent(143)),
    }
}
