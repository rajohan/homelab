pub(crate) mod install;
pub(crate) mod plan;
mod postgres;
use crate::{Result, command};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet, HashSet, btree_map::Entry},
    fs,
    path::Path,
    time::SystemTime,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Observation {
    planner: u64,
    pub items: Vec<Package>,
    pub repository_metadata_at: Option<String>,
}
#[derive(Serialize)]
pub struct Package {
    id: String,
    name: String,
    kind: &'static str,
    installed: String,
    available: Option<String>,
    status: &'static str,
    held: bool,
    security: bool,
}
#[derive(Default)]
struct Policy {
    installed: Option<String>,
    candidate: Option<String>,
    /// The newest version a repository offers, beside a locally built one.
    repository: Option<String>,
    /// Whether a security archive offers that version.
    repository_security: bool,
    security: bool,
    /// Whether any source besides dpkg's own status file lists the package.
    archived: bool,
    indexes: BTreeSet<String>,
    /// Whether the archive still rolls the candidate out to a share of the machines.
    phased: bool,
}

fn platform(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}
fn package(name: &str) -> bool {
    !name.is_empty()
        && name.len() < 181
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"+.-".contains(&c))
}
fn sources(data: &str) -> HashSet<&str> {
    let mut security = HashSet::new();
    let mut current = None;
    for line in data.lines().map(str::trim) {
        if let Some((n, url)) = line.split_once(char::is_whitespace)
            && n.parse::<i32>().is_ok()
        {
            current = Some(url.trim());
            continue;
        }
        if let Some(tags) = line.strip_prefix("release ")
            && tags.split(',').any(|tag| {
                tag.strip_prefix("a=")
                    .is_some_and(|archive| archive.contains("security"))
            })
            && let Some(file) = current.take()
        {
            security.insert(file);
        }
    }
    security
}
fn read_policies(
    data: &str,
    security: &HashSet<&str>,
    native: &str,
) -> Result<BTreeMap<String, Policy>> {
    let mut policies = BTreeMap::new();
    let mut current = None;
    let mut candidate_sources = false;
    let mut repository_sources = false;
    for ln in data.lines() {
        if !ln.starts_with(char::is_whitespace)
            && let Some(header) = ln.trim().strip_suffix(':')
        {
            let (pkg, arch) = header.split_once(':').unwrap_or((header, native));
            if !package(pkg) || !platform(arch) {
                return Err("Invalid package policy identity".into());
            }
            let Entry::Vacant(entry) = policies.entry(format!("{pkg}:{arch}")) else {
                return Err("Duplicate package policy".into());
            };
            current = Some(entry.insert(Policy::default()));
            candidate_sources = false;
            repository_sources = false;
            continue;
        }
        let Some(policy) = &mut current else {
            continue;
        };
        let line = ln.trim();
        if let Some(version) = line.strip_prefix("Installed: ") {
            policy.installed = (version != "(none)").then(|| version.to_owned());
            continue;
        }
        if let Some(version) = line.strip_prefix("Candidate: ") {
            policy.candidate = (version != "(none)").then(|| version.to_owned());
            continue;
        }
        let table = line.strip_prefix("*** ").unwrap_or(line);
        if let Some((version, priority)) = table.split_once(char::is_whitespace)
            && priority
                .split_whitespace()
                .next()
                .is_some_and(|p| p.parse::<i32>().is_ok())
        {
            candidate_sources = policy.candidate.as_deref() == Some(version);
            if candidate_sources {
                policy.phased = priority.contains("(phased ");
            }
            // The table lists the newest version first.
            if policy.repository.is_none() && !version.contains("+local") {
                policy.repository = Some(version.to_owned());
            }
            repository_sources = policy.repository.as_deref() == Some(version);
            continue;
        }
        if let Some((priority, location)) = line.split_once(char::is_whitespace)
            && priority.parse::<i32>().is_ok()
        {
            let location = location.trim();
            if location != "/var/lib/dpkg/status" {
                policy.archived = true;
                if candidate_sources {
                    policy.indexes.insert(location.to_owned());
                }
            }
            if (candidate_sources || repository_sources) && security.contains(location) {
                policy.security |= candidate_sources;
                policy.repository_security |= repository_sources;
            }
        }
    }
    Ok(policies)
}
fn metadata() -> Result<Option<String>> {
    fn modified(p: &Path) -> Result<Option<SystemTime>> {
        match fs::metadata(p) {
            Ok(m) if m.is_file() => Ok(Some(m.modified()?)),
            Ok(_) => Ok(None),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
    let mut stamp = modified(Path::new("/var/lib/apt/periodic/update-success-stamp"))?;
    if stamp.is_none() {
        for entry in fs::read_dir("/var/lib/apt/lists")? {
            let entry = entry?;
            if entry.file_name().to_string_lossy().ends_with("InRelease")
                && let Some(t) = modified(&entry.path())?
            {
                stamp = Some(stamp.map_or(t, |s| s.min(t)));
            }
        }
    }
    Ok(stamp.map(|time| {
        DateTime::<Utc>::from(time).to_rfc3339_opts(SecondsFormat::Micros, true)
    }))
}
async fn native_arch() -> Result<String> {
    let arch = command::run("/usr/bin/dpkg", ["--print-architecture"]).await?;
    let arch = arch.trim();
    if !platform(arch) {
        return Err("Invalid local package architecture".into());
    }
    Ok(arch.to_owned())
}

async fn newer(candidate: &str, installed: &str) -> Result<bool> {
    let (result, _) = command::capture(
        "/usr/bin/dpkg",
        ["--compare-versions", candidate, "gt", installed],
        false,
    )
    .await?;
    match result.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err("APT candidate version could not be compared".into()),
    }
}

async fn upgrade() -> Result<String> {
    command::run(
        "/usr/bin/apt-get",
        [
            "--simulate",
            "--no-remove",
            "--no-install-recommends",
            "--with-new-pkgs",
            "upgrade",
        ],
    )
    .await
}

pub async fn observe() -> Result<Observation> {
    let native = native_arch().await?;
    let format = "--showformat=${db:Status-Status}\t${db:Status-Want}\t${Package}\t${Architecture}\t${Version}\n";
    let installed = command::run("/usr/bin/dpkg-query", ["--show", format]).await?;
    let mut packages = BTreeMap::new();
    for line in installed.lines() {
        let cols = line.split('\t').collect::<Vec<_>>();
        if cols.len() != 5 {
            return Err("Invalid dpkg status row".into());
        }
        if cols[0] != "installed" {
            continue;
        }
        if !package(cols[2])
            || !platform(cols[3])
            || cols[4].is_empty()
            || cols[4].len() > 200
        {
            return Err("Invalid installed package".into());
        }
        let arch = if cols[3] == "all" {
            native.as_str()
        } else {
            cols[3]
        };
        let name = format!("{}:{arch}", cols[2]);
        if packages
            .insert(name, (cols[4].to_owned(), cols[1] == "hold"))
            .is_some()
            || packages.len() > 5000
        {
            return Err(
                "Installed package count is ambiguous or exceeds the limit".into()
            );
        }
    }
    let feed = command::run("/usr/bin/apt-cache", ["policy"]).await?;
    let security = sources(&feed);
    let names = packages.keys().map(String::as_str).collect::<Vec<_>>();
    let mut items = Vec::new();
    // Positions in `items` of the updates whose archive rolls them out in phases.
    let mut phased = Vec::new();
    for chunk in names.chunks(250) {
        let data = command::run(
            "/usr/bin/apt-cache",
            std::iter::once("policy").chain(chunk.iter().copied()),
        )
        .await?;
        let mut policies = read_policies(&data, &security, &native)?;
        for &name in chunk {
            let (installed, held) = &packages[name];
            let policy = policies
                .remove(name)
                .ok_or("APT omitted an installed package")?;
            if policy.installed.as_ref() != Some(installed) {
                return Err("Package changed during observation".into());
            }
            // A package installed from a file that no APT source lists is one APT never
            // updates, so it would show as current forever. Such a program is followed
            // as a native application instead, as code-server is on Main.
            if !policy.archived {
                continue;
            }
            let status = match &policy.candidate {
                None => "unknown",
                Some(version) if version == installed => "current",
                Some(version) if newer(version, installed).await? => "available",
                Some(_) => "current",
            };
            // A local build is pinned above the repository, so APT never offers what
            // the distribution publishes after it. A newer revision there is shown as
            // its own entry, outside the installable apt: namespace: it is rebuilt.
            if let (Some((base, _)), Some(revision)) =
                (installed.split_once("+local"), &policy.repository)
                && newer(revision, base).await?
            {
                items.push(Package {
                    id: format!("local-build:{name}"),
                    name: format!("{name} (manual rebuild of the local package)"),
                    kind: "os",
                    installed: installed.to_owned(),
                    available: Some(revision.clone()),
                    status: "available",
                    held: false,
                    security: policy.repository_security,
                });
            }
            if status == "available" && policy.phased {
                phased.push(items.len());
            }
            items.push(Package {
                id: format!("apt:{name}"),
                name: name.to_string(),
                kind: "os",
                installed: installed.to_owned(),
                available: policy.candidate,
                status,
                held: *held,
                security: status == "available" && policy.security,
            });
        }
    }
    // Ubuntu offers a phased update to a growing share of the machines. APT names it as
    // the candidate everywhere, and installs it only where the rollout has arrived. Until
    // then it is no update for this machine, as in APT's own list of upgrades.
    if !phased.is_empty() {
        let plan = upgrade().await?;
        let offered = plan::changes_from_upgrade(&plan)?;
        for at in phased {
            let item = &mut items[at];
            let (name, arch) = item.name.split_once(':').ok_or("Invalid package name")?;
            let candidate = item.available.as_deref().unwrap_or("");
            if !offered.contains(&(name, arch, candidate))
                && !offered.contains(&(name, "all", candidate))
            {
                item.available = Some(item.installed.clone());
                item.status = "current";
                item.security = false;
            }
        }
    }
    if packages.keys().any(|name| {
        postgres::server_major(name.split(':').next().unwrap_or(name)).is_some()
    }) {
        match postgres::migrations(&packages, &native).await {
            Ok(migrations) => items.extend(migrations),
            Err(_) => items.push(Package {
                id: "postgresql:cluster-discovery".into(),
                name: "PostgreSQL major version check".into(),
                kind: "os",
                installed: "Unknown".into(),
                available: None,
                status: "unknown",
                held: false,
                security: false,
            }),
        }
    }
    Ok(Observation {
        planner: homelab_versions::SAMBA_PLANNER,
        items,
        repository_metadata_at: metadata()?,
    })
}
