//! The maintenance worker, Mira and the terminal host use only the deployment's SSH identity and known-hosts file.
use tokio::process::Command;

pub(crate) fn client(
    host: &str,
    port: u16,
    user: &str,
    identity: &str,
    known_hosts: &str,
) -> Command {
    command(host, port, user, identity, known_hosts, false)
}

/// An interactive login shell. The caller supplies a local pseudoterminal as the
/// controlling terminal, so OpenSSH requests a remote one and forwards window changes.
#[cfg(target_os = "linux")]
pub(crate) fn interactive(
    host: &str,
    port: u16,
    user: &str,
    identity: &str,
    known_hosts: &str,
) -> Command {
    command(host, port, user, identity, known_hosts, true)
}

fn command(
    host: &str,
    port: u16,
    user: &str,
    identity: &str,
    known_hosts: &str,
    terminal: bool,
) -> Command {
    let mut ssh = Command::new("/usr/bin/ssh");
    ssh.args(["-F", "/dev/null"]);
    if terminal {
        // Pass every byte, including the `~.` escape, to the remote shell.
        ssh.args(["-tt", "-e", "none"]);
    } else {
        ssh.arg("-T");
    }
    ssh.args([
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=yes",
        "-o",
        "IdentitiesOnly=yes",
        "-o",
        "IdentityAgent=none",
        "-o",
        "ForwardAgent=no",
        "-o",
        "ControlPath=none",
        "-o",
        "ClearAllForwardings=yes",
        "-o",
        "ConnectTimeout=10",
        "-o",
        "ServerAliveInterval=15",
        "-o",
        "ServerAliveCountMax=2",
        "-o",
        &format!("UserKnownHostsFile={}", known_hosts),
        "-o",
        "GlobalKnownHostsFile=/dev/null",
        "-i",
        identity,
        "-p",
        &port.to_string(),
        "-l",
        user,
        "--",
        host,
    ])
    .env_clear()
    .envs([
        ("PATH", "/usr/bin:/bin"),
        ("HOME", "/nonexistent"),
        ("LANG", "C"),
    ])
    .kill_on_drop(true);
    if terminal {
        // OpenSSH sends TERM with the pseudoterminal request.
        ssh.env("TERM", "xterm-256color");
    }
    ssh
}
