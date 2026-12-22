//! Only the approved hosts, the pinned host key and this PC's agent identity
//! participate. Never use the interactive SSH configuration for a health check.
use super::{Hosts, Job, PUBLIC};
use homelab_browser::wire::ssh::Host;
use std::{
    io::{self, Read, Write},
    os::windows::io::AsRawHandle,
    path::Path,
    ptr::null_mut,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Pipes::PeekNamedPipe;

// A live, pinned session has to echo this check's unique value. Keep stdin
// open for the round trip and close only our own supervised process tree.
fn round_trip(mut job: Job, deadline: Instant) -> io::Result<bool> {
    let challenge = uuid::Uuid::new_v4().simple().to_string();
    job.input
        .as_mut()
        .ok_or(io::ErrorKind::BrokenPipe)?
        .write_all(challenge.as_bytes())?;
    let mut response = [0u8; 32];
    while Instant::now() < deadline && !job.exited()? {
        let output = job.output.as_mut().ok_or(io::ErrorKind::BrokenPipe)?;
        let mut count = 0;
        if unsafe {
            PeekNamedPipe(
                output.as_raw_handle(),
                null_mut(),
                0,
                null_mut(),
                &mut count,
                null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        if count >= response.len() as u32 {
            output.read_exact(&mut response)?;
            return Ok(count == response.len() as u32
                && response == challenge.as_bytes()
                && !job.exited()?
                && job.stop_and_confirm()?);
        }
        thread::sleep(Duration::from_millis(30));
    }
    Ok(false)
}

pub(super) fn unlocked(tools: &Path, dir: &Path) -> bool {
    let Some(public) = dir.join(PUBLIC).to_str().map(str::to_owned) else {
        return false;
    };
    let Ok(mut job) =
        Job::spawn(&tools.join("ssh-add.exe"), &["-T".into(), public], true)
    else {
        return false;
    };
    drop(job.input.take());
    let start = Instant::now();
    while let Ok(false) = job.exited() {
        if start.elapsed() > Duration::from_secs(5) {
            return false;
        }
        thread::sleep(Duration::from_millis(40));
    }
    job.exit_code().is_ok_and(|code| code == 0)
}

fn login(tools: &Path, dir: &Path, alias: &str, host: &Host) -> io::Result<Job> {
    let user = if alias == "ha" { "root" } else { "rajohan" };
    let options = [
        "-F",
        "none",
        "-T",
        "-o",
        "BatchMode=yes",
        "-o",
        "ConnectionAttempts=1",
        "-o",
        "ConnectTimeout=4",
        "-o",
        "StrictHostKeyChecking=yes",
        "-o",
        "HostKeyAlgorithms=ssh-ed25519",
        "-o",
        &format!("HostKeyAlias=homelab-{alias}"),
        "-o",
        "UserKnownHostsFile=~/.ssh/known_hosts_homelab",
        "-o",
        "GlobalKnownHostsFile=none",
        "-o",
        "VerifyHostKeyDNS=no",
        "-o",
        "UpdateHostKeys=no",
        "-o",
        "IdentitiesOnly=yes",
        "-o",
        "PreferredAuthentications=publickey",
        "-o",
        "ClearAllForwardings=yes",
        "-i",
        dir.join(PUBLIC)
            .to_str()
            .ok_or(io::ErrorKind::InvalidInput)?,
        "-l",
        user,
        "-p",
        "22",
        "--",
        &host.address.to_string(),
        "exec /bin/cat",
    ]
    .map(str::to_owned);
    Job::spawn(&tools.join("ssh.exe"), &options, true)
}

pub(super) fn accessible(tools: &Path, dir: &Path, hosts: &Hosts) -> Vec<String> {
    let mut verified = Vec::new();
    let targets: Vec<_> = hosts.0.iter().collect();
    for batch in targets.chunks(4) {
        thread::scope(|scope| {
            // Send and read each challenge independently. One stalled SSH
            // session must not consume another host's response window.
            let mut pending = Vec::new();
            for &(name, host) in batch {
                if let Ok(check) = thread::Builder::new().spawn_scoped(scope, move || {
                    let deadline = Instant::now() + Duration::from_secs(7);
                    login(tools, dir, name, host)
                        .and_then(|job| round_trip(job, deadline))
                        .unwrap_or(false)
                }) {
                    pending.push((name, check));
                }
            }
            for (name, check) in pending {
                if check.join().unwrap_or(false) {
                    verified.push(name.clone());
                }
            }
        });
    }
    verified
}
