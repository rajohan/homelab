//! Both the maintenance worker and Mira use only the deployment's SSH identity and known-hosts file.
use tokio::process::Command;

pub(crate) fn client(
    host: &str,
    port: u16,
    user: &str,
    identity: &str,
    known_hosts: &str,
) -> Command {
    let mut ssh = Command::new("/usr/bin/ssh");
    ssh.args([
        "-F",
        "/dev/null",
        "-T",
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
    ssh
}
