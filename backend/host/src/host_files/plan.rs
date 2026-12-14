//! An offline inventory of this release. Never consult the machine running the tool.
use super::{Entry, Rollout, needs, table};
use crate::{Result, inventory, publish, software};
use homelab_versions::targets::{Driver, Recipe, Target};
use serde_json::{Value, json};
use std::collections::BTreeSet;

// The shipped units use single-line directives. Keep each consumer's allowlist
// explicit so the recovery plan never includes full commands or environment values.
fn directives(body: &str) -> impl Iterator<Item = (&str, &str)> {
    body.lines().filter_map(|line| {
        let (name, value) = line.split_once('=')?;
        Some((name.trim(), value.trim()))
    })
}

/// Programs used by validators, units, registered native updates and host setup.
pub(super) fn programs(host: &str, registry: &[Target]) -> Vec<String> {
    let mut paths = BTreeSet::new();
    let mut note = |program: &str| {
        if program.starts_with('/') {
            paths.insert(program.to_owned());
        }
    };
    for (program, hosts) in needs::PROGRAMS {
        if hosts.contains(&host) {
            note(program);
        }
    }
    for entry in table::FILES.iter().filter(|e| e.hosts.contains(&host)) {
        if let Rollout::Checked { check, .. } | Rollout::Guarded { check } = entry.rollout
            && let Some(program) = check.first()
        {
            note(program);
        }
        if !entry.path.starts_with("/etc/systemd/system/") {
            continue;
        }
        for (directive, command) in directives(&String::from_utf8_lossy(entry.body)) {
            if !matches!(
                directive,
                "ExecCondition"
                    | "ExecStartPre"
                    | "ExecStart"
                    | "ExecStartPost"
                    | "ExecReload"
                    | "ExecStop"
                    | "ExecStopPost"
            ) {
                continue;
            }
            let program = command
                .trim_start_matches(['-', '@', '+', '!', ':'])
                .split_whitespace()
                .next()
                .unwrap_or_default();
            note(program);
        }
    }

    // A service installed outside this release can have only a drop-in here.
    // Its executable (for example AdGuard Home) then lives in the update recipe.
    for target in registry
        .iter()
        .filter(|t| software::belongs_to(host, t, registry))
    {
        let Driver::Native { recipe, .. } = &target.driver else {
            continue;
        };
        match recipe {
            Recipe::Component { binary, .. } | Recipe::Binary { binary, .. } => {
                note(binary)
            }
            Recipe::Nextcloud { php, .. } => note(php),
            Recipe::Bootloader { updater, .. } => note(updater),
            Recipe::Tool { links, .. } => {
                for link in links {
                    note(&link.path);
                }
            }
            Recipe::Exporter { .. } | Recipe::Package { .. } => {}
        }
    }
    paths.into_iter().collect()
}

pub(super) fn external_paths(host: &str) -> Vec<String> {
    needs::SECRETS
        .iter()
        .filter(|(_, hosts)| hosts.contains(&host))
        .map(|(path, _)| (*path).to_owned())
        .chain(std::iter::once(publish::token(host)))
        .collect()
}

/// Required before creating accounts. The rest of the catalog may be staged
/// while a package or its validator is still missing.
pub(super) fn prerequisites(host: &str) -> (Vec<&'static str>, BTreeSet<&'static str>) {
    let mut tools = vec!["/usr/bin/systemctl", "/usr/sbin/useradd"];
    if needs::GROUPS.iter().any(|(_, hosts)| hosts.contains(&host)) {
        tools.push("/usr/sbin/groupadd");
    }
    if needs::DIVERSIONS.iter().any(|d| d.hosts.contains(&host)) {
        tools.push("/usr/bin/dpkg-divert");
    }
    let groups = needs::ACCOUNTS
        .iter()
        .filter(|account| account.hosts.contains(&host))
        .flat_map(|account| account.groups.iter().copied())
        .filter(|group| {
            !needs::GROUPS
                .iter()
                .any(|(name, hosts)| name == group && hosts.contains(&host))
        })
        .collect();
    (tools, groups)
}

/// A shipped local-device mount may be staged before its disk is attached.
/// Keep remote sources and mount options out of the offline report.
pub(super) fn mount_device(entry: &Entry) -> Option<&'static str> {
    if !entry.path.ends_with(".mount") {
        return None;
    }
    std::str::from_utf8(entry.body)
        .ok()?
        .lines()
        .filter_map(|line| line.trim().strip_prefix("What="))
        .find(|path| path.starts_with("/dev/"))
}

/// Preserve the declared relationships, including which unit or drop-in supplied
/// them. Ordering alone does not start a dependency. Only paths from file-backed
/// credentials are useful here. Never export environment values or commands.
fn unit_inputs(host: &str) -> Vec<Value> {
    let mut inputs = Vec::new();
    for entry in table::FILES
        .iter()
        .filter(|e| e.hosts.contains(&host) && e.path.starts_with("/etc/systemd/system/"))
    {
        for (directive, value) in directives(&String::from_utf8_lossy(entry.body)) {
            let values = match directive {
                "After"
                | "Before"
                | "PartOf"
                | "Requires"
                | "Wants"
                | "Requisite"
                | "Conflicts"
                | "Unit"
                | "WantedBy"
                | "RequiresMountsFor"
                | "StateDirectory"
                | "RuntimeDirectory"
                | "ReadWritePaths"
                | "User"
                | "Group"
                | "SupplementaryGroups"
                | "DynamicUser" => value.split_whitespace().collect::<Vec<_>>(),
                "WorkingDirectory"
                | "ConditionPathExists"
                | "ConditionPathIsMountPoint"
                | "AssertPathExists"
                | "AssertPathIsMountPoint"
                    if value.starts_with('/') =>
                {
                    vec![value]
                }
                "What" if mount_device(entry) == Some(value) => vec![value],
                "Where" if entry.path.ends_with(".mount") && value.starts_with('/') => {
                    vec![value]
                }
                "LoadCredential" => match value.split_once(':') {
                    Some((_, path)) if path.starts_with('/') => vec![path],
                    _ => continue,
                },
                _ => continue,
            };
            inputs
                .push(json!({"file":entry.path, "directive":directive, "values":values}));
        }
    }
    inputs
}

/// Show bootstrap inputs and the scope of each update inventory, without file
/// bodies, command arguments, credentials or any claims about installed state.
pub(crate) fn plan(host: &str) -> Result<Value> {
    let files = table::FILES
        .iter()
        .filter(|e| e.hosts.contains(&host))
        .map(|e| {
            let rollout = match e.rollout {
                Rollout::Plain => "plain",
                Rollout::Checked { .. } => "checked",
                Rollout::Guarded { .. } => "guarded",
            };
            json!({
               "path": e.path, "mode": format!("{:04o}", e.mode),
               "group": e.group, "rollout": rollout
            })
        })
        .collect::<Vec<_>>();
    if files.is_empty() {
        return Err("host_files_unknown_host".into());
    }
    let (tools, required_groups) = prerequisites(host);
    let groups = needs::GROUPS
        .iter()
        .filter(|(_, hosts)| hosts.contains(&host))
        .map(|(group, _)| group)
        .collect::<Vec<_>>();
    let accounts = needs::ACCOUNTS
        .iter()
        .filter(|a| a.hosts.contains(&host))
        .map(|a| json!({"name":a.name,"home":a.home,"shell":a.shell,"groups":a.groups}))
        .collect::<Vec<_>>();
    let directories = needs::DIRECTORIES
        .iter()
        .filter(|d| d.hosts.contains(&host))
        .map(|d| {
            json!({
                "path": d.path, "owner": d.owner,
                "group": d.group, "mode": format!("{:04o}", d.mode)
            })
        })
        .collect::<Vec<_>>();
    let links = needs::LINKS
        .iter()
        .filter(|(_, _, hosts)| hosts.contains(&host))
        .map(|(path, target, _)| json!({"path":path,"target":target}))
        .collect::<Vec<_>>();
    let diversions = needs::DIVERSIONS
        .iter()
        .filter(|d| d.hosts.contains(&host))
        .map(|d| json!({"path":d.path,"aside":d.aside,"target":d.link}))
        .collect::<Vec<_>>();
    let registry = software::registered()?;
    let mut targets = Vec::new();
    let mut guests = Vec::new();
    for t in &registry {
        if software::belongs_to(host, t, &registry) {
            targets
                .push(json!({"id": t.id, "source": t.source, "revision": t.revision()}));
        } else if let Driver::HomeAssistant { guest, vmid, .. } = &t.driver
            && registry.iter().any(|parent| {
                parent.source == host
                    && parent.host.eq_ignore_ascii_case(&t.host)
                    && parent.port == t.port
            })
        {
            guests.push(json!({
                "guest": guest, "vmid": vmid, "id": t.id,
                "source": t.source, "revision": t.revision()
            }));
        }
    }
    Ok(json!({
        "host":host, "version":env!("CARGO_PKG_VERSION"), "catalog":super::catalog(host),
        "prerequisites":{"programs":tools,"groups":required_groups,"systemd":true},
        "groups":groups, "accounts":accounts, "directories":directories,
        "files":files, "links":links, "diversions":diversions,
        "programs":programs(host, &registry), "externalPaths":external_paths(host),
        "unitInputs":unit_inputs(host),
        "inventory":inventory::registered(host)?, "updateTargets":targets,
        "guestTargets":guests,
    }))
}
