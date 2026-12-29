//! Validate the effect of a read pipeline before independent intent review.
//! Only plain shell words, separators and pipes enter this grammar. A filter
//! must consume stdin only, never take a filename, run code or write a file.
use super::registered::{Recipe, token};

pub(super) fn eligible(command: &str) -> bool {
    let mut stages = 0;
    command
        .trim_end_matches('\n')
        .split([';', '\n'])
        .flat_map(|s| s.split("&&"))
        .all(|line| {
            line.split('|').enumerate().all(|(index, stage)| {
                stages += 1;
                stages <= 16
                    && words(stage).is_some_and(|args| {
                        if index == 0 {
                            read(&args)
                        } else {
                            filter(&args)
                        }
                    })
            })
        })
}

/// An optional live producer for an isolated analysis. One simple command,
/// without shell syntax or redirects. Its arguments are checked by the
/// same policy used when reading the data without a filter.
pub(super) fn producer(command: &str) -> bool {
    command.len() <= 4096 && words(command).is_some_and(|args| read(&args))
}

// One foreground process that only transforms input. In particular a shell
// or a pipeline cannot inherit this classification for later terminal writes.
pub(super) fn stream(command: &str) -> bool {
    words(command).is_some_and(|args| matches!(args.as_slice(), ["cat"]) || filter(&args))
}

fn words(stage: &str) -> Option<Vec<&str>> {
    if !stage
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b" \t_/.:@,+-%=".contains(&b))
    {
        return None;
    }
    let args: Vec<_> = stage.split_ascii_whitespace().collect();
    (1..=32).contains(&args.len()).then_some(args)
}

/// Build one elevated metadata read. No caller paths, sudo options, pipelines,
/// journal entries or SQL reach a privileged program through this grammar.
pub(super) fn controlled_read(host: &str, command: &str) -> Option<String> {
    if !super::ssh_review::supported(host) || command.len() > 4096 {
        return None;
    }
    let words = words(command)?;
    let ["sudo" | "/usr/bin/sudo", "-n", rest @ ..] = words.as_slice() else {
        return None;
    };
    let [program, args @ ..] = rest.strip_prefix(&["--"]).unwrap_or(rest) else {
        return None;
    };
    let path = match (*program, args) {
        ("id" | "/usr/bin/id", [] | ["-u" | "-un" | "-g"]) => "/usr/bin/id",
        ("whoami" | "/usr/bin/whoami", []) => "/usr/bin/whoami",
        ("systemctl" | "/usr/bin/systemctl", _) if system(args, false) => {
            "/usr/bin/systemctl"
        }
        ("journalctl" | "/usr/bin/journalctl", ["--disk-usage"]) => "/usr/bin/journalctl",
        ("/usr/local/libexec/homelab-host", ["database-sizes"]) if host == "db" => {
            "/usr/local/libexec/homelab-host"
        }
        _ => return None,
    };
    let mut result = format!("/usr/bin/sudo -n -- {path}");
    for arg in args {
        result.push(' ');
        result.push_str(arg);
    }
    Some(result)
}

fn count(value: &str) -> bool {
    value.bytes().all(|b| b.is_ascii_digit())
        && matches!(value.parse::<u16>(), Ok(1..=500))
}

fn filter(args: &[&str]) -> bool {
    match args {
        ["head" | "tail", "-n", n] => count(n),
        ["head" | "tail" | "wc" | "sort" | "uniq" | "sha256sum"]
        | ["wc", "-l" | "-c" | "-w"]
        | ["sort", "-n" | "-r" | "-nr" | "-rn" | "-u"]
        | ["uniq", "-c"] => true,
        ["grep", "-F" | "-Fi" | "-iF" | "-Fv", pattern] => token(pattern, 128, b"._-:@/"),
        _ => false,
    }
}

fn read(args: &[&str]) -> bool {
    match args {
        ["id" | "whoami" | "hostname" | "uptime" | "nproc" | "lsblk" | "df" | "free"]
        | ["id", "-un" | "-u" | "-g"]
        | ["hostname", "-f"]
        | ["uptime", "-p"]
        | ["uname", "-a" | "-r" | "-m" | "-s"]
        | ["date", "-Is"]
        | ["date", "-u", "-Is"]
        | ["free", "-h" | "-m" | "-g"]
        | ["lsblk", "-f"]
        | [
            "cat",
            "/etc/os-release" | "/proc/loadavg" | "/proc/meminfo" | "/proc/uptime",
        ]
        | ["ip", "-br", "addr" | "link"]
        | ["ip", "route"]
        | ["ip", "-4" | "-6", "route"]
        | ["ss", "-s"]
        | ["zpool", "list" | "status"]
        | ["zfs" | "qm" | "pct", "list"]
        | ["/usr/local/libexec/homelab-host", "--version"] => true,
        ["lsblk", "-o", fields] => fields.split(',').all(|field| {
            matches!(
                field,
                "NAME"
                    | "SIZE"
                    | "TYPE"
                    | "FSTYPE"
                    | "MOUNTPOINTS"
                    | "MOUNTPOINT"
                    | "RO"
                    | "FSAVAIL"
                    | "FSUSE%"
                    | "MODEL"
            )
        }),
        ["df", "-h" | "-hT" | "-Th" | "-i" | "-hi" | "-H", paths @ ..] => {
            paths.iter().all(|p| p.starts_with('/'))
        }
        ["du", "-xh", "-d", "1", "--", path] => path.starts_with('/'),
        ["dpkg-query", "--show", package] => Recipe::PackageVersion {
            package: package.to_string(),
        }
        .command()
        .is_some(),
        ["docker", cmd @ ..] => containers(cmd),
        ["systemctl", cmd @ ..] => system(cmd, true),
        ["journalctl", cmd @ ..] => journal(cmd),
        _ => false,
    }
}

fn containers(args: &[&str]) -> bool {
    match args {
        ["ps", flags @ ..] | ["container", "ls", flags @ ..] => {
            flags.iter().all(|flag| {
                matches!(
                    *flag,
                    "-a" | "--all" | "-q" | "--quiet" | "--no-trunc" | "--latest"
                )
            })
        }
        ["compose" | "image" | "network" | "volume", "ls"]
        | ["system", "df"]
        | ["system", "df", "-v"] => true,
        ["stats", "--no-stream", names @ ..] => {
            names.iter().all(|s| token(s, 128, b"._-"))
        }
        ["logs", "--tail", n, name] => count(n) && token(name, 128, b"._-"),
        _ => false,
    }
}

fn service(unit: &str) -> bool {
    unit.ends_with(".service") && token(unit, 255, b".@_-")
}

fn system(args: &[&str], include_logs: bool) -> bool {
    let no_pager = args.contains(&"--no-pager");
    let args: Vec<_> = args
        .iter()
        .copied()
        .filter(|a| !matches!(*a, "--no-pager" | "--plain" | "--full"))
        .collect();
    match &args[..] {
        ["is-system-running"] => true,
        ["--failed"]
        | ["list-timers"]
        | ["list-timers", "--all"]
        | ["list-units", "--type=service", "--all"]
        | ["list-units", "--failed"] => no_pager,
        ["is-active" | "is-failed", first, others @ ..] => {
            service(first) && others.iter().all(|s| service(s))
        }
        ["status", unit] => include_logs && no_pager && service(unit),
        ["show", unit, "-p" | "--property", properties] => {
            no_pager
                && service(unit)
                && properties.split(',').all(|p| {
                    matches!(
                        p,
                        "Id" | "ActiveState"
                            | "SubState"
                            | "LoadState"
                            | "NRestarts"
                            | "MainPID"
                            | "Result"
                            | "MemoryCurrent"
                            | "CPUUsageNSec"
                            | "ActiveEnterTimestamp"
                    )
                })
        }
        _ => false,
    }
}

fn journal(mut args: &[&str]) -> bool {
    if matches!(
        args,
        ["--disk-usage"]
            | ["--list-boots", "--no-pager"]
            | ["--no-pager", "--list-boots"]
    ) {
        return true;
    }
    let (mut unit, mut lines, mut pager) = (false, false, false);
    while !args.is_empty() {
        args = match args {
            ["--no-pager", rest @ ..] => {
                pager = true;
                rest
            }
            ["-b" | "--boot" | "-x" | "--utc" | "-q", rest @ ..] => rest,
            [
                "-p" | "--priority",
                "err" | "warning" | "crit" | "info",
                rest @ ..,
            ] => rest,
            ["-n" | "--lines", n, rest @ ..] if !lines && count(n) => {
                lines = true;
                rest
            }
            ["-u" | "--unit", name, rest @ ..] if !unit && service(name) => {
                unit = true;
                rest
            }
            _ => return false,
        }
    }
    unit && lines && pager
}
