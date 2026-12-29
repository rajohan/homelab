//! The privileged launcher takes no arguments or configuration from a model.
//! Only the unprivileged service may consume a command from standard input.
use super::Result;
use std::{
    fs,
    io::{self, IsTerminal, Read},
    os::fd::AsFd,
    os::unix::{
        fs::{MetadataExt, PermissionsExt, symlink},
        process::CommandExt,
    },
    path::Path,
    process::Command,
};

const PROPERTIES: &[&str] = &[
    "DynamicUser=yes",
    "PrivatePIDs=yes",
    "PrivateDevices=yes",
    "PrivateIPC=yes",
    "PrivateNetwork=yes",
    "PrivateMounts=yes",
    "NoNewPrivileges=yes",
    "CapabilityBoundingSet=",
    "ProtectHome=yes",
    "ProtectControlGroups=yes",
    "ProtectKernelLogs=yes",
    "ProtectKernelModules=yes",
    "ProtectKernelTunables=yes",
    "ProtectHostname=yes",
    "ProtectClock=yes",
    "ProtectSystem=strict",
    "LockPersonality=yes",
    "RestrictSUIDSGID=yes",
    "RestrictRealtime=yes",
    "RemoveIPC=yes",
    "RestrictNamespaces=yes",
    "SystemCallArchitectures=native",
    "SystemCallFilter=@system-service",
    "SystemCallFilter=~@network-io @mount @debug @privileged @reboot @swap @resources",
    "SystemCallErrorNumber=EPERM",
    "LimitCORE=0",
    "TasksMax=24",
    "MemoryMax=192M",
    "MemorySwapMax=0",
    "CPUQuota=50%",
    "RuntimeMaxSec=300s",
    "TimeoutStopSec=2s",
    "TemporaryFileSystem=/tmp:rw,noexec,nosuid,nodev,size=32M",
    "BindReadOnlyPaths=/usr/bin /usr/bin:/bin /usr/lib /usr/lib:/lib -/usr/lib64 -/usr/lib64:/lib64 -/usr/share/zoneinfo /usr/local/libexec/homelab-host:/inspect /etc/os-release /etc/hostname /etc/debian_version /var/lib/dpkg/status",
    "MountAPIVFS=no",
    "WorkingDirectory=/tmp",
    "ProcSubset=pid",
    // Resolve inside RootDirectory. The host's /sys is a different mount.
    "InaccessiblePaths=+/sys",
    "BindReadOnlyPaths=/proc/meminfo:/host/meminfo /proc/loadavg:/host/loadavg /proc/uptime:/host/uptime /proc/cpuinfo:/host/cpuinfo",
    "UMask=0077",
    "PrivateTmp=no",
];

// On Debian an executable such as /usr/bin/awk can point back through
// /etc/alternatives. Recreate only links between already exposed binaries.
// No host configuration directory or regular file is copied or mounted.
fn link_alternatives(root: &Path) -> Result<()> {
    let alternatives = Path::new("/etc/alternatives");
    if !alternatives.try_exists()? {
        return Ok(());
    }
    let bin = Path::new("/usr/bin");
    let links = root.join("etc/alternatives");
    fs::create_dir_all(&links)?;
    for dir in [root.join("etc"), links.clone()] {
        fs::set_permissions(dir, fs::Permissions::from_mode(0o755))?;
    }
    for entry in fs::read_dir(alternatives)? {
        let entry = entry?;
        let Ok(target) = fs::read_link(entry.path()) else {
            continue;
        };
        if target.parent() == Some(bin)
            && fs::read_link(bin.join(entry.file_name())).ok() == Some(entry.path())
        {
            symlink(target, links.join(entry.file_name()))?;
        }
    }
    Ok(())
}

pub(super) fn launch() -> Result<i32> {
    // Never bind a host terminal or its controlling session into the guest.
    if io::stdin().is_terminal()
        || io::stdout().is_terminal()
        || io::stderr().is_terminal()
    {
        return Err("An inspection requires standard streams".into());
    }
    // The guest sees an empty directory, never the host tree. Put it on the
    // actual root filesystem so its capacity counters are real. /run is
    // usually tmpfs and would silently report a different disk.
    let root = tempfile::Builder::new()
        .prefix(".homelab-inspect-")
        .tempdir_in("/")?;
    link_alternatives(root.path())?;
    let marker = root.path().join(".inspection");
    fs::write(&marker, marker_contents()?)?;
    fs::set_permissions(marker, fs::Permissions::from_mode(0o444))?;
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o755))?;
    let result = Command::new("/usr/bin/systemd-run")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .args([
            "--no-ask-password",
            "--quiet",
            "--wait",
            "--collect",
            "--pipe",
            "--service-type=exec",
            "--expand-environment=no",
        ])
        .arg(format!(
            "--property=RootDirectory={}",
            root.path().display()
        ))
        .args(PROPERTIES.iter().map(|p| format!("--property={p}")))
        .args(["--", "/inspect", "inspect-command"])
        .status()?;
    Ok(result.code().unwrap_or(125))
}

fn marker_contents() -> Result<String> {
    Ok(format!("v2:{}", fs::metadata("/")?.dev()))
}

// Neither a direct invocation of the child nor a partially applied systemd
// policy can turn the input frame into a command on the host.
pub(super) fn child() -> Result<()> {
    let status = fs::read_to_string("/proc/self/status")?;
    let field = |name: &str| {
        status
            .lines()
            .find_map(|l| l.strip_prefix(name))
            .map(str::trim)
    };
    if std::process::id() != 1
        || field("Uid:").is_none_or(|ids| {
            !ids.split_ascii_whitespace()
                .all(|id| id.parse::<u32>().is_ok_and(|n| n != 0))
        })
        || field("CapBnd:") != Some("0000000000000000")
        || field("NoNewPrivs:") != Some("1")
        || field("Seccomp:") != Some("2")
        || fs::read_to_string("/.inspection")? != marker_contents()?
        || fs::exists("/etc/passwd")?
        || fs::exists("/proc/cmdline")?
        || fs::exists("/run/host")?
        || !matches!(fs::read_dir("/sys"), Err(e) if e.kind() == io::ErrorKind::PermissionDenied)
    {
        return Err("Incomplete inspection isolation".into());
    }
    let mut header = [0; 8];
    let mut input = fs::File::from(io::stdin().as_fd().try_clone_to_owned()?);
    input.read_exact(&mut header)?;
    // A new executor requires a verified inspection filesystem for an
    // automatic route. Older launchers reject this non-hexadecimal prefix.
    let header = std::str::from_utf8(&header)?;
    let len = usize::from_str_radix(header.strip_prefix('R').unwrap_or(header), 16)?;
    if !(1..=32768).contains(&len) {
        return Err("Invalid inspection length".into());
    }
    let mut command = vec![0; len];
    input.read_exact(&mut command)?;
    Err(Command::new("/bin/sh")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", "/tmp")
        .env("LANG", "C")
        .arg("-c")
        .arg(String::from_utf8(command)?)
        .exec()
        .into())
}
