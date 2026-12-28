use crate::Result;
use std::{
    ffi::OsStr,
    process::{ExitStatus, Stdio},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    process::Command,
};

const LIMIT: usize = 2_000_000;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Limit {
    Output,
    Timeout,
}

impl std::fmt::Display for Limit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Output => "Host command exceeded its output limit",
            Self::Timeout => "Host command timed out",
        })
    }
}

impl std::error::Error for Limit {}

async fn read(reader: impl AsyncRead + Unpin) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    reader
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut data)
        .await?;
    if data.len() > LIMIT {
        return Err(Limit::Output.into());
    }
    Ok(data)
}

/// A process is killed if its deadline expires or another collector drops its future.
pub async fn capture(
    path: &str,
    args: impl IntoIterator<Item = impl AsRef<OsStr>>,
    stderr: bool,
) -> Result<(ExitStatus, String)> {
    capture_with_timeout(path, args, stderr, Duration::from_secs(15)).await
}

pub async fn capture_with_timeout(
    path: &str,
    args: impl IntoIterator<Item = impl AsRef<OsStr>>,
    stderr: bool,
    duration: Duration,
) -> Result<(ExitStatus, String)> {
    capture_in(path, args, stderr, duration, None).await
}

pub async fn capture_in(
    path: &str,
    args: impl IntoIterator<Item = impl AsRef<OsStr>>,
    stderr: bool,
    duration: Duration,
    release_dir: Option<&std::path::Path>,
) -> Result<(ExitStatus, String)> {
    let (status, text, _) =
        capture_identified(path, args, stderr, duration, release_dir).await?;
    Ok((status, text))
}

pub(crate) async fn capture_identified(
    path: &str,
    args: impl IntoIterator<Item = impl AsRef<OsStr>>,
    stderr: bool,
    duration: Duration,
    release_dir: Option<&std::path::Path>,
) -> Result<(ExitStatus, String, u32)> {
    capture_command(prepared(path, args, stderr, release_dir)?, None, duration).await
}
pub(crate) async fn capture_command(
    command: Command,
    input: Option<&[u8]>,
    duration: Duration,
) -> Result<(ExitStatus, String, u32)> {
    let (status, mut out, errors, pid) =
        capture_streams(command, input, duration).await?;
    out.extend(errors);
    Ok((status, String::from_utf8(out)?, pid))
}

pub(crate) async fn capture_streams(
    mut command: Command,
    input: Option<&[u8]>,
    duration: Duration,
) -> Result<(ExitStatus, Vec<u8>, Vec<u8>, u32)> {
    if input.is_some() {
        command.stdin(Stdio::piped());
    }
    let mut child = command.spawn()?;
    let pid = child.id().ok_or("missing_host_process")?;
    #[cfg(unix)]
    let mut group = ProcessGroup(child.id());
    let stdout = child.stdout.take().ok_or("Missing stdout")?;
    let err = child.stderr.take();
    let stdin = child.stdin.take();
    let result = tokio::time::timeout(duration, async {
        let (status, out, errors, ()) = tokio::try_join!(
            async {
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(child.wait().await?)
            },
            read(stdout),
            async {
                match err {
                    Some(err) => read(err).await,
                    None => Ok(vec![]),
                }
            },
            async {
                if let (Some(mut stream), Some(body)) = (stdin, input) {
                    stream.write_all(body).await?;
                }
                Ok(())
            }
        )?;
        if out.len() + errors.len() > LIMIT {
            return Err(Limit::Output.into());
        }
        Ok((status, out, errors, pid))
    })
    .await
    .map_err(|_| Limit::Timeout)?;
    #[cfg(unix)]
    if result.is_ok() {
        group.0 = None;
    }
    result
}

pub(crate) fn prepared(
    path: &str,
    args: impl IntoIterator<Item = impl AsRef<OsStr>>,
    stderr: bool,
    release_dir: Option<&std::path::Path>,
) -> Result<Command> {
    if !std::path::Path::new(path).is_absolute() {
        return Err("Expected an absolute executable path".into());
    }
    let mut command = Command::new(path);
    command
        .args(args)
        .env_clear()
        .envs([
            ("LC_ALL", "C"),
            ("PATH", "/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"),
            ("HOME", "/nonexistent"),
        ])
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(if stderr {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    if path == "/usr/bin/apt-get" {
        command
            .env("DEBIAN_FRONTEND", "noninteractive")
            .env("NEEDRESTART_MODE", "l");
    }
    if let Some(dir) = release_dir {
        command.current_dir(dir);
        for key in [
            "HOME",
            "DOCKER_CONFIG",
            "DOPPLER_TOKEN",
            "DOPPLER_CONFIG_DIR",
        ] {
            if let Some(v) = std::env::var_os(key) {
                command.env(key, v);
            }
        }
    }
    #[cfg(unix)]
    command.process_group(0);
    Ok(command)
}

pub async fn backup_to(
    path: &str,
    args: &[String],
    dir: &std::path::Path,
    mut file: std::fs::File,
) -> Result<()> {
    use std::io::Write;
    let mut command = prepared(path, args, false, Some(dir))?;
    let mut child = command.spawn()?;
    #[cfg(unix)]
    let mut group = ProcessGroup(child.id());
    let mut stdout = child.stdout.take().ok_or("Missing stdout")?;
    let result: Result<()> = tokio::time::timeout(Duration::from_secs(900), async {
        let mut total = 0u64;
        let mut buf = vec![0; 128 * 1024];
        loop {
            let len = stdout.read(&mut buf).await?;
            if len == 0 {
                break;
            }
            total += len as u64;
            if total > 8 << 30 {
                return Err("backup_size_limit".into());
            }
            crate::release::require_space(&file, len)?;
            file.write_all(&buf[..len])?;
        }
        if !child.wait().await?.success() {
            return Err("command_failed".into());
        }
        file.sync_all()?;
        Ok(())
    })
    .await
    .map_err(|_| Limit::Timeout)?;
    #[cfg(unix)]
    if result.is_ok() {
        group.0 = None;
    }
    result
}

#[cfg(unix)]
struct ProcessGroup(Option<u32>);
#[cfg(unix)]
impl Drop for ProcessGroup {
    fn drop(&mut self) {
        if let Some(pid) = self
            .0
            .and_then(|p| i32::try_from(p).ok())
            .filter(|p| *p > 1)
        {
            // The child was started as its own process group. Bound wrappers as well as their children.
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
            }
        }
    }
}

pub async fn run(
    path: &str,
    args: impl IntoIterator<Item = impl AsRef<OsStr>>,
) -> Result<String> {
    let (status, output) = capture(path, args, false).await?;
    if !status.success() {
        return Err("A local inventory source is unavailable".into());
    }
    Ok(output)
}
