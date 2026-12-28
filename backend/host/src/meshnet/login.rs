//! Give the official CLI a private terminal for its password prompt. A token in
//! argv, an environment variable, a shell script or a transcript is observable.
use super::{Fault, Outcome};
use std::{
    fs::File,
    io::{self, Write},
    os::fd::{AsRawFd, FromRawFd},
    process::Stdio,
    time::Duration,
};
use tokio::io::AsyncReadExt;

const FAILED: Fault = Fault("NordVPN login failed; check the gateway privately");
const PROMPT: &[u8] = b"Enter access token: ";

fn terminal() -> io::Result<(File, File)> {
    let mut master = -1;
    let mut slave = -1;
    // Both output pointers are writable. No name, attributes or window size requested.
    if unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    // openpty returned two fresh file descriptors, now owned by these files.
    let (master, slave) =
        unsafe { (File::from_raw_fd(master), File::from_raw_fd(slave)) };
    for fd in [&master, &slave] {
        // Only the descriptor explicitly duplicated onto stdin should survive exec.
        if unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    let fd = slave.as_raw_fd();
    let mut mode = std::mem::MaybeUninit::uninit();
    // The slave is a live terminal and tcgetattr initializes mode on success.
    if unsafe { libc::tcgetattr(fd, mode.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut mode = unsafe { mode.assume_init() };
    mode.c_lflag &= !(libc::ECHO | libc::ECHONL);
    // Suppress echo even if input arrives before the CLI changes its terminal mode.
    if unsafe { libc::tcsetattr(fd, libc::TCSANOW, &mode) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((master, slave))
}

pub(super) async fn sign_in(home: &std::path::Path, token: &str) -> Outcome<()> {
    let (mut master, slave) = terminal()?;
    let mut cli = super::cli(home, &["login", "--token"])?;
    let mut child = cli.stdin(slave).stderr(Stdio::null()).spawn()?;
    let mut stdout = child.stdout.take().ok_or(FAILED)?;
    // Never answer a consent dialog or another unexpected prompt.
    tokio::time::timeout(Duration::from_secs(35), async {
        let mut prefix = [0; PROMPT.len()];
        stdout.read_exact(&mut prefix).await.map_err(|_| FAILED)?;
        if prefix != PROMPT {
            return Err(FAILED);
        }
        writeln!(master, "{token}")?;
        tokio::io::copy(&mut stdout.take(8192), &mut tokio::io::sink()).await?;
        if !child.wait().await?.success() {
            return Err(FAILED);
        }
        Ok(())
    })
    .await
    .map_err(|_| FAILED)?
}
