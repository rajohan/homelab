//! Review the transaction chosen by APT with recommendations disabled. New shared
//! libraries can follow mandatory dependency edges from an approved OS update.
use super::{package, platform};
use crate::{Result, command};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub(super) name: String,
    pub(super) installed: String,
    pub(super) available: String,
}
#[derive(Serialize, PartialEq, Eq, Debug)]
pub struct Change {
    pub name: String,
    pub arch: String,
    pub installed: Option<String>,
    pub candidate: String,
}
#[derive(Serialize)]
pub struct Plan {
    #[serde(skip)]
    pub(super) archives: Vec<super::install::Archive>,
    /// The exact packages to name on APT's command line.
    #[serde(skip)]
    pub(super) named: Vec<String>,
    pub changes: Vec<Change>,
    pub automatic: bool,
    pub reason: Option<&'static str>,
}
impl Plan {
    fn review(changes: Vec<Change>, reason: &'static str) -> Self {
        Self {
            archives: Vec::new(),
            named: Vec::new(),
            changes,
            automatic: false,
            reason: Some(reason),
        }
    }
}
static INST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^Inst ([^ ]+)(?: \[([^\]]+)\])? \(([^ ]+) (.*) \[([a-z0-9-]+)\]\)(?: \[[^\]]*\])?$").unwrap()
});

pub(super) fn version(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 200
        && s.as_bytes()[0].is_ascii_digit()
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".:~+-".contains(&c))
}
pub(super) fn package_id(name: &str) -> Result<(&str, &str)> {
    let (n, a) = name
        .split_once(':')
        .ok_or("Expected an architecture-qualified package")?;
    if !package(n) || !platform(a) {
        return Err("Invalid package identity".into());
    }
    Ok((n, a))
}
pub(super) fn changes_from_upgrade(data: &str) -> Result<BTreeSet<(&str, &str, &str)>> {
    data.lines()
        .filter(|l| l.starts_with("Inst "))
        .map(|line| {
            let m = INST.captures(line).ok_or("Unrecognized APT upgrade plan")?;
            let raw = m.get(1).unwrap().as_str();
            let (n, a) = raw
                .split_once(':')
                .unwrap_or((raw, m.get(5).unwrap().as_str()));
            Ok((n, a, m.get(3).unwrap().as_str()))
        })
        .collect()
}
fn changes(data: &str) -> Result<Vec<Change>> {
    let mut seen = BTreeSet::new();
    let mut changes = Vec::new();
    for line in data.lines() {
        if line.starts_with("Remv ") || line.starts_with("Purg ") {
            return Err("apt_removal_required".into());
        }
        if !line.starts_with("Inst ") {
            continue;
        }
        let m = INST.captures(line).ok_or("Unrecognized APT install plan")?;
        let (name, arch) = m[1].split_once(':').unwrap_or((&m[1], &m[5]));
        let installed = m.get(2).map(|v| v.as_str().to_string());
        if !package(name)
            || !platform(arch)
            || (arch != &m[5] && &m[5] != "all")
            || !version(&m[3])
            || installed.as_deref().is_some_and(|v| !version(v))
            || !seen.insert((name.to_owned(), arch.to_owned()))
            || seen.len() > 500
        {
            return Err("Invalid APT transaction".into());
        }
        changes.push(Change {
            name: name.to_owned(),
            arch: arch.to_owned(),
            installed,
            candidate: m[3].to_owned(),
        });
    }
    Ok(changes)
}

type Fields = BTreeMap<String, String>;
fn candidate_fields(data: &str, change: &Change) -> Result<Fields> {
    let mut matches = Vec::new();
    for section in data.trim().split("\n\n") {
        let mut fields = Fields::new();
        let mut last = "";
        for line in section.lines() {
            if line.starts_with([' ', '\t']) {
                if let Some(v) = fields.get_mut(last) {
                    v.push(' ');
                    v.push_str(line.trim());
                }
            } else if let Some((k, v)) = line.split_once(':') {
                last = k;
                if matches!(
                    k,
                    "Package"
                        | "Version"
                        | "Architecture"
                        | "Source"
                        | "Section"
                        | "Priority"
                        | "Essential"
                        | "Protected"
                        | "Depends"
                        | "Pre-Depends"
                        | "SHA256"
                ) {
                    fields.insert(k.to_owned(), v.trim().to_owned());
                }
            }
        }
        if fields.get("Package") == Some(&change.name)
            && fields.get("Version") == Some(&change.candidate)
            && fields
                .get("Architecture")
                .is_some_and(|v| v == &change.arch || v == "all")
        {
            if fields.get("SHA256").is_none_or(|v| {
                v.len() != 64 || !v.bytes().all(|b| b.is_ascii_hexdigit())
            }) {
                return Err("Candidate has no archive checksum".into());
            }
            matches.push(fields);
        }
    }
    let first = matches.pop().ok_or("Candidate metadata changed")?;
    if matches.iter().any(|f| f != &first) {
        return Err("Conflicting candidate metadata".into());
    }
    Ok(first)
}

/// Match package index identities, not URLs guessed from a version or package name.
/// Only the native distro's trusted release indexes qualify a new library.
fn trusted_indexes(
    data: &str,
    origin_name: &str,
    host: Option<&str>,
) -> BTreeSet<String> {
    data.lines()
        .filter_map(|line| {
            let parts = line.split('|').collect::<Vec<_>>();
            let [site, suite, component, arch, "Packages", "yes", origin] =
                parts.as_slice()
            else {
                return None;
            };
            if *origin != origin_name
                || host.is_some_and(|h| {
                    url::Url::parse(site)
                        .ok()
                        .and_then(|u| u.host_str().map(str::to_owned))
                        .as_deref()
                        != Some(h)
                })
            {
                return None;
            }
            Some(format!("{site} {suite}/{component} {arch} Packages"))
        })
        .collect()
}
fn candidate_indexes(policy: &str, ver: &str) -> BTreeSet<String> {
    let mut selected = false;
    let mut indexes = BTreeSet::new();
    for line in policy.lines() {
        let trimmed = line.trim().strip_prefix("*** ").unwrap_or(line.trim());
        let Some((first, rest)) = trimmed.split_once(char::is_whitespace) else {
            continue;
        };
        let rest = rest.trim();
        if rest
            .split_whitespace()
            .next()
            .is_some_and(|p| p.parse::<i32>().is_ok())
        {
            selected = first == ver;
        } else if selected
            && first.parse::<i32>().is_ok()
            && rest != "/var/lib/dpkg/status"
        {
            indexes.insert(rest.to_owned());
        }
    }
    indexes
}
fn hard_dependencies(fields: &Fields) -> impl Iterator<Item = &str> {
    ["Depends", "Pre-Depends"]
        .into_iter()
        .filter_map(|k| fields.get(k))
        .flat_map(|v| v.split(','))
        // An alternative or virtual dependency requires separate operator review.
        .filter(|g| !g.contains('|'))
        .filter_map(|g| g.split_whitespace().next())
}
fn library(fields: &Fields) -> bool {
    fields.get("Section").and_then(|s| s.rsplit('/').next()) == Some("libs")
        && fields.get("Essential").is_none_or(|s| s == "no")
        && fields.get("Protected").is_none_or(|s| s == "no")
        && !fields
            .get("Priority")
            .is_some_and(|s| s == "required" || s == "important")
}
fn required_libraries(
    changes: &[Change],
    all: &[Fields],
    target_arch: &str,
) -> BTreeSet<usize> {
    let mut seen: BTreeSet<usize> = changes
        .iter()
        .enumerate()
        .filter(|(_, c)| c.installed.is_some())
        .map(|(i, _)| i)
        .collect();
    let mut queue = seen.iter().copied().collect::<Vec<_>>();
    while let Some(index) = queue.pop() {
        for dep in hard_dependencies(&all[index]) {
            for (i, c) in changes.iter().enumerate() {
                if c.installed.is_some()
                    || seen.contains(&i)
                    || (c.arch != target_arch && c.arch != "all")
                    || !library(&all[i])
                {
                    continue;
                }
                let (n, a) = dep.split_once(':').unwrap_or((dep, c.arch.as_str()));
                if n == c.name && a == c.arch {
                    seen.insert(i);
                    queue.push(i);
                }
            }
        }
    }
    seen
}

async fn simulate(named: &[String]) -> Result<Vec<Change>> {
    let mut args = vec![
        "--simulate",
        "--no-remove",
        "--no-install-recommends",
        "install",
    ];
    args.extend(named.iter().map(String::as_str));
    changes(&command::run("/usr/bin/apt-get", args).await?)
}
/// The other installed packages built from the selected package's source at the
/// same version, each at the version the selected package moves to.
async fn siblings(req: &Request) -> Result<Vec<String>> {
    let Some((_, _, source)) = installed(&req.name).await? else {
        return Ok(Vec::new());
    };
    let (root, _) = package_id(&req.name)?;
    let all = command::run(
        "/usr/bin/dpkg-query",
        [
            "--show",
            "--showformat=${db:Status-Status}\t${Package}\t${Architecture}\t${Version}\t${source:Package}\n",
        ],
    )
    .await?;
    Ok(all
        .lines()
        .filter_map(|line| match *line.split('\t').collect::<Vec<_>>() {
            ["installed", name, arch, v, src]
                if src == source
                    && v == req.installed
                    && name != root
                    && package(name)
                    && platform(arch) =>
            {
                Some(format!("{name}:{arch}={}", req.available))
            }
            _ => None,
        })
        .take(64)
        .collect())
}

pub async fn inspect(req: Request) -> Result<Plan> {
    resolve(&req, true).await
}

pub(super) async fn resolve(req: &Request, automatic: bool) -> Result<Plan> {
    let (root, arch) = package_id(&req.name)?;
    if !version(&req.installed) || !version(&req.available) {
        return Err("Invalid package version".into());
    }
    let mut named = vec![format!("{}={}", req.name, req.available)];
    let mut changes = simulate(&named).await?;
    // A package that pins its source's other packages to one version, as
    // dbus-user-session does with `dbus-daemon (= V) | dbus-broker`, makes APT
    // satisfy the alternative with a new package when one of them moves alone.
    // Moving the installed packages of that source together needs nothing new.
    if changes.iter().any(|c| c.installed.is_none()) {
        let mut together = named.clone();
        together.extend(siblings(req).await?);
        if together.len() > 1
            && let Ok(joint) = simulate(&together).await
            && joint.iter().all(|c| c.installed.is_some())
        {
            named = together;
            changes = joint;
        }
    }
    if !changes.iter().any(|c| {
        c.name == root
            && (c.arch == arch || c.arch == "all")
            && c.installed.as_deref() == Some(&req.installed)
            && c.candidate == req.available
    }) {
        return Err("apt_candidate_changed".into());
    }
    // An explicit version can bypass Ubuntu's phased rollout. Check the ordinary
    // resolver for this machine before approving an unattended transaction.
    if automatic {
        let regular = command::run(
            "/usr/bin/apt-get",
            [
                "--simulate",
                "--no-remove",
                "--no-install-recommends",
                "--with-new-pkgs",
                "upgrade",
            ],
        )
        .await?;
        let offered = changes_from_upgrade(&regular)?;
        if changes.iter().any(|c| {
            !offered.contains(&(c.name.as_str(), c.arch.as_str(), c.candidate.as_str()))
        }) {
            return Ok(Plan::review(changes, "apt_candidate_deferred"));
        }
    }
    let holds = command::run("/usr/bin/apt-mark", ["showhold"]).await?;
    for c in &changes {
        if holds
            .lines()
            .any(|id| id == c.name || id == format!("{}:{}", c.name, c.arch))
        {
            return Ok(Plan::review(changes, "apt_held"));
        }
        // A locally built package carries a patch its replacement would drop.
        if c.installed.as_deref().is_some_and(|v| v.contains("+local")) {
            return Ok(Plan::review(changes, "apt_local_build"));
        }
        if let Some(old) = &c.installed {
            let class = homelab_versions::change(
                &serde_json::json!({"id":format!("apt:{}",c.name),"kind":"os","status":"available","installed":old,"available":c.candidate}),
            );
            let (direction, _) = command::capture(
                "/usr/bin/dpkg",
                ["--compare-versions", &c.candidate, "gt", old],
                false,
            )
            .await?;
            if !direction.success() || automatic && !matches!(class, "minor" | "patch") {
                return Ok(Plan::review(changes, "apt_dependency_review"));
            }
        }
    }
    let mut metadata = Vec::with_capacity(changes.len());
    let mut origins = Vec::with_capacity(changes.len());
    for c in &changes {
        let name = format!("{}:{}", c.name, c.arch);
        let policy = command::run("/usr/bin/apt-cache", ["policy", &name]).await?;
        if !policy
            .lines()
            .any(|s| s.trim().strip_prefix("Candidate: ") == Some(&c.candidate))
        {
            return Ok(Plan::review(changes, "apt_candidate_changed"));
        }
        origins.push(candidate_indexes(&policy, &c.candidate));
        let exact = format!("{name}={}", c.candidate);
        metadata.push(candidate_fields(
            &command::run("/usr/bin/apt-cache", ["show", &exact]).await?,
            c,
        )?);
    }
    if automatic && changes.iter().any(|c| c.installed.is_none()) {
        let list = command::run("/usr/bin/apt-get", ["indextargets","--format","$(SITE)|$(RELEASE)|$(COMPONENT)|$(ARCHITECTURE)|$(IDENTIFIER)|$(TRUSTED)|$(ORIGIN)", "Identifier: Packages"]).await?;
        let release = std::fs::read_to_string("/etc/os-release")?;
        let distro = match release
            .lines()
            .find_map(|s| s.strip_prefix("ID="))
            .map(|s| s.trim_matches('"'))
        {
            Some("ubuntu") => "Ubuntu",
            Some("debian") => "Debian",
            _ => "",
        };
        let distro_indexes = trusted_indexes(&list, distro, None);
        let from_distro = !distro.is_empty()
            && origins
                .iter()
                .all(|idx| !idx.is_empty() && idx.is_subset(&distro_indexes));
        let required = required_libraries(&changes, &metadata, arch);
        let root_index = changes
            .iter()
            .position(|c| c.name == root && (c.arch == arch || c.arch == "all"))
            .ok_or("apt_candidate_changed")?;
        let root_origins = &origins[root_index];
        for (i, c) in changes
            .iter()
            .enumerate()
            .filter(|(_, c)| c.installed.is_none())
        {
            if from_distro && required.contains(&i) {
                continue;
            }
            if !kernel::successor(
                req,
                c,
                &metadata[root_index],
                &metadata[i],
                root_origins,
                &origins[i],
                &list,
            )
            .await?
            {
                return Ok(Plan::review(changes, "apt_dependency_review"));
            }
        }
    }
    let archives = changes
        .iter()
        .zip(metadata)
        .map(|(c, m)| super::install::Archive {
            name: c.name.clone(),
            old: c.installed.clone(),
            arch: m["Architecture"].clone(),
            new: c.candidate.clone(),
            checksum: m["SHA256"].to_ascii_lowercase(),
        })
        .collect();
    Ok(Plan {
        changes,
        archives,
        named,
        automatic: true,
        reason: None,
    })
}

mod kernel;
pub(super) async fn installed(name: &str) -> Result<Option<(String, String, String)>> {
    let found = installed_exact(name).await?;
    let Some((base, arch)) = name.split_once(':') else {
        return Ok(found);
    };
    if found.is_some() || arch == "all" {
        return Ok(found);
    }
    // APT exposes an Architecture: all package under the host architecture.
    // dpkg-query only resolves its physical package as :all.
    Ok(installed_exact(&format!("{base}:all"))
        .await?
        .filter(|(_, a, _)| a == "all"))
}

async fn installed_exact(name: &str) -> Result<Option<(String, String, String)>> {
    let (status, text) = command::capture("/usr/bin/dpkg-query", ["--show", "--showformat=${db:Status-Status}\t${Version}\t${Architecture}\t${source:Package}", "--", name], false).await?;
    match status.code() {
        Some(1) => Ok(None),
        Some(0) => match text.trim_end().split('\t').collect::<Vec<_>>().as_slice() {
            ["installed", v, a, src] if version(v) && platform(a) && package(src) => {
                Ok(Some((v.to_string(), a.to_string(), src.to_string())))
            }
            ["config-files" | "not-installed", ..] => Ok(None),
            _ => Err("apt_package_incomplete".into()),
        },
        _ => Err("apt_status_unavailable".into()),
    }
}
