use super::*;
use std::{fs, path::Path};
pub(super) fn executable(pid: u32, expected: &str) -> bool {
    fs::read_link(format!("/proc/{pid}/exe"))
        .ok()
        .and_then(|p| {
            p.to_str()
                .map(|s| s.strip_suffix(" (deleted)").unwrap_or(s).to_owned())
        })
        .as_deref()
        == Some(expected)
}
pub(super) async fn implementation(p: Profile) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        // geteuid has no preconditions.
        require(
            unsafe { libc::geteuid() } == 0
                && fs::metadata("/usr/bin/systemd-run")?.permissions().mode() & 0o111
                    != 0,
            "implementation",
        )?;
    }
    require(cfg!(target_os = "linux"), "implementation")?;
    let release = fs::read_to_string("/etc/os-release")?;
    let values = fields(&release);
    let value = |k: &str| values.get(k).map(|s| s.trim_matches('"'));
    let (os, version, systemd) = if p == Profile::Main {
        ("ubuntu", "26.04", "259")
    } else {
        ("debian", "13", "257")
    };
    require(
        value("ID") == Some(os) && value("VERSION_ID") == Some(version),
        "implementation",
    )?;
    let sys = run(SYSTEMCTL, &["--version"]).await?;
    require(
        sys.split_whitespace().take(2).eq(["systemd", systemd]),
        "implementation",
    )?;
    let dbus = run("/usr/bin/dbus-daemon", &["--version"]).await?;
    require(
        dbus.split_whitespace().any(|s| s.starts_with("1.16.")),
        "implementation",
    )
}
#[cfg(target_os = "linux")]
pub(super) fn package_locks() -> Result<()> {
    use std::os::fd::AsRawFd;
    for name in ["/var/lib/dpkg/lock-frontend", "/var/lib/dpkg/lock"] {
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(name)
            .map_err(|_| "workloads")?;
        // lockf checks the POSIX record lock used by dpkg. The new descriptor is at offset zero.
        require(
            unsafe { libc::lockf(file.as_raw_fd(), libc::F_TLOCK, 0) } == 0,
            "workloads",
        )?;
    }
    Ok(())
}
#[cfg(not(target_os = "linux"))]
pub(super) fn package_locks() -> Result<()> {
    Err("implementation".into())
}

pub(super) fn nut_uid() -> Result<u32> {
    let raw = fs::read_to_string(Path::new("/etc/passwd"))?;
    let mut found = raw
        .lines()
        .filter(|s| s.starts_with("nut:"))
        .map(|s| s.split(':').nth(2).and_then(|v| v.parse::<u32>().ok()));
    found
        .next()
        .flatten()
        .filter(|_| found.next().is_none())
        .ok_or_else(|| "ups".into())
}

#[cfg(target_os = "linux")]
pub(super) fn reconnect_manager() -> Result<()> {
    require(executable(1, "/usr/lib/systemd/systemd"), "implementation")?;
    // PID 1 belongs to this host namespace and the executable was verified above.
    require(unsafe { libc::kill(1, libc::SIGUSR1) } == 0, "login")
}
#[cfg(not(target_os = "linux"))]
pub(super) fn reconnect_manager() -> Result<()> {
    Err("implementation".into())
}

#[cfg(target_os = "linux")]
pub(super) async fn reconnect_user(unit: &str, pid: u32) -> Result<()> {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    require(pid > 1, "clients")?;
    // pidfd_open returns an owned descriptor. Holding it prevents signaling a reused PID.
    let raw =
        unsafe { libc::syscall(libc::SYS_pidfd_open, libc::pid_t::try_from(pid)?, 0u32) };
    require(raw >= 0, "clients")?;
    let fd = unsafe { OwnedFd::from_raw_fd(raw.try_into()?) };
    require(
        properties(unit, &["MainPID"]).await?["MainPID"] == pid.to_string()
            && executable(pid, "/usr/lib/systemd/systemd"),
        "clients",
    )?;
    let signal = libc::SIGRTMIN() + 25;
    require(
        signal <= libc::SIGRTMAX()
            && unsafe {
                libc::syscall(
                    libc::SYS_pidfd_send_signal,
                    fd.as_raw_fd(),
                    signal,
                    std::ptr::null::<libc::siginfo_t>(),
                    0u32,
                )
            } == 0,
        "clients",
    )
}
#[cfg(not(target_os = "linux"))]
pub(super) async fn reconnect_user(_: &str, _: u32) -> Result<()> {
    Err("implementation".into())
}
