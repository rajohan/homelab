//! Automatic review can only narrow this set. The host shell never receives a
//! model-selected argument outside a fixed vocabulary or a validated recipe.
use super::registered::Recipe;

pub(super) fn eligible(command: &str) -> bool {
    let mut count = 0;
    command
        .trim_end_matches('\n')
        .split([';', '\n'])
        .flat_map(|line| line.split("&&"))
        .all(|line| {
            count += 1;
            count <= 16 && read(line.trim_matches([' ', '\t']))
        })
}

fn read(line: &str) -> bool {
    if matches!(
        line,
        "id" | "id -un"
            | "whoami"
            | "hostname"
            | "hostname -f"
            | "uname -a"
            | "uname -r"
            | "uname -m"
            | "cat /etc/os-release"
            | "uptime"
            | "uptime -p"
            | "date -Is"
            | "date -u -Is"
            | "df -h"
            | "df -hT"
            | "df -i"
            | "free -h"
            | "free -m"
            | "lsblk"
            | "lsblk -f"
            | "lsblk -o NAME,SIZE,TYPE,FSTYPE,MOUNTPOINTS"
            | "cat /proc/loadavg"
            | "cat /proc/meminfo"
            | "nproc"
            | "ip -br addr"
            | "ip -br link"
            | "ip route"
            | "ip -6 route"
            | "ss -s"
            | "systemctl is-system-running"
            | "systemctl --failed --no-pager"
            | "systemctl --no-pager --failed"
            | "systemctl --no-pager list-timers --all"
            | "systemctl --no-pager --plain list-units --type=service --all"
            | "journalctl --disk-usage"
            | "journalctl --list-boots --no-pager"
            | "docker ps"
            | "docker ps -a"
            | "docker compose ls"
            | "docker system df"
            | "docker stats --no-stream"
            | "docker image ls"
            | "zpool list"
            | "zpool status"
            | "zfs list"
            | "qm list"
            | "pct list"
            | "/usr/local/libexec/homelab-host --version"
    ) {
        return true;
    }
    let Some((prefix, value)) = line.rsplit_once(' ') else {
        return false;
    };
    // Match the exact bytes of an existing, server-built diagnostic. In
    // particular a path that would need shell quoting cannot match here.
    let recipe = match prefix {
        "df -h" => Recipe::FilesystemUsage { path: value.into() },
        "du -xh -d 1 --" => Recipe::DirectoryUsage { path: value.into() },
        "systemctl is-active" => Recipe::ServiceState { unit: value.into() },
        "journalctl --no-pager -n 50 -u" => Recipe::ServiceJournal { unit: value.into() },
        "dpkg-query --show" => Recipe::PackageVersion {
            package: value.into(),
        },
        _ => return false,
    };
    recipe.command().as_deref() == Some(line)
}
