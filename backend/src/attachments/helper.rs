//! Helper modes of this binary that read untrusted files. Each runs as a short-lived child
//! with no environment and no provider credentials, a time limit and, on Linux, limits on
//! memory and processor time, so a parser that hangs or runs away cannot harm the server.

use crate::Error;
use std::{process::Stdio, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
};

/// How long a helper may run before it is killed.
const TIME: Duration = Duration::from_secs(10);

/// Run a fixed helper mode of this binary. Write request data to stdin in order,
/// without copying a whole file to prepend a header. Collect at most `limit` bytes.
/// `Err` means the helper could not start. `Ok(None)` means it failed,
/// crashed, hit a limit, timed out or wrote more than `limit`. Dropping the future kills it.
pub(super) async fn run(
    args: &[&'static str],
    input: &[&[u8]],
    limit: usize,
) -> Result<Option<Vec<u8>>, Error> {
    let unavailable = || Error::precondition("The file helper could not start.");
    let mut command = Command::new(std::env::current_exe().map_err(|_| unavailable())?);
    command
        .args(args)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    let mut child = command.spawn().map_err(|_| unavailable())?;
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take())
    else {
        return Ok(None);
    };
    let finished = tokio::time::timeout(TIME, async {
        let send = async {
            for part in input {
                stdin.write_all(part).await?;
            }
            stdin.shutdown().await?;
            drop(stdin);
            Ok::<_, std::io::Error>(())
        };
        let receive = async {
            let mut output = Vec::new();
            stdout
                .take(limit as u64 + 1)
                .read_to_end(&mut output)
                .await?;
            Ok::<_, std::io::Error>(output)
        };
        let ((), output) = tokio::try_join!(send, receive).ok()?;
        // A helper that writes too much is killed rather than waited for.
        if output.len() > limit {
            return None;
        }
        child
            .wait()
            .await
            .is_ok_and(|status| status.success())
            .then_some(output)
    })
    .await;
    Ok(finished.ok().flatten())
}

/// Bound this process before it reads a helper's input: on Linux, 512 MiB of address space
/// and 15 seconds of processor time. An allocation past the memory limit aborts the helper.
pub(super) fn confine() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "linux")]
    for (resource, limit) in
        [(libc::RLIMIT_AS, 512 * 1024 * 1024), (libc::RLIMIT_CPU, 15)]
    {
        let limit = libc::rlimit {
            rlim_cur: limit,
            rlim_max: limit,
        };
        // The pointer refers to an initialized rlimit and is used only during this call.
        if unsafe { libc::setrlimit(resource, &limit) } != 0 {
            return Err("The file helper could not set its limits.".into());
        }
    }
    Ok(())
}
