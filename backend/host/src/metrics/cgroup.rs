use super::{Fields, Result, read};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Component, Path, PathBuf},
};

type Cpus = BTreeSet<u16>;
pub(crate) fn cpus(text: &str) -> Result<Cpus> {
    let mut cpus = Cpus::new();
    for part in text.split(',') {
        let (lo, hi) = part.split_once('-').unwrap_or((part, part));
        let number = |s: &str| -> Result<u16> {
            if s.is_empty() || s.len() > 5 || !s.bytes().all(|b| b.is_ascii_digit()) {
                return Err("invalid_cpu_range".into());
            }
            Ok(s.parse()?)
        };
        let (lo, hi) = (number(lo)?, number(hi)?);
        if hi < lo {
            return Err("invalid_cpu_range".into());
        }
        cpus.extend(lo..=hi);
    }
    Ok(cpus)
}
fn integer(s: &str) -> Result<u128> {
    if s.is_empty() || s.len() > 24 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err("invalid_cgroup_counter".into());
    }
    Ok(s.parse()?)
}
fn fields(s: &str, key: &str) -> Result<u128> {
    let value = s
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            Some((parts.next()?, parts.next()?, parts.next()))
        })
        .find(|(k, _, end)| *k == key && end.is_none())
        .ok_or("missing_cgroup_counter")?
        .1;
    integer(value)
}
pub(super) struct Unit {
    pub path: PathBuf,
    pub seconds: f64,
    pub memory: Option<u128>,
    pub pids: u128,
    pub network: [Option<u128>; 2],
    pub disk: [Option<u128>; 2],
}
impl Unit {
    pub(super) fn read(root: &Path, fields_: &Fields<'_>) -> Result<Self> {
        let group = Path::new(fields_.get("ControlGroup").ok_or("missing_unit_cgroup")?);
        let relative = group.strip_prefix("/")?;
        if relative.as_os_str().is_empty()
            || relative
                .components()
                .any(|p| !matches!(p, Component::Normal(_)))
        {
            return Err("invalid_unit_cgroup".into());
        }
        let path = root.join(relative).canonicalize()?;
        if path == root || !path.starts_with(root) {
            return Err("invalid_unit_cgroup".into());
        }
        let stat = |name: &str| read(&path.join(name));
        let memory = optional(&path.join("memory.current"))?
            .as_deref()
            .map(|current| -> Result<u128> {
                Ok(integer(current)?
                    .saturating_sub(fields(&stat("memory.stat")?, "inactive_file")?))
            })
            .transpose()?;
        let optional = |flag: &str, name: &str| {
            if fields_.get(flag) == Some(&"yes") {
                fields_.get(name).and_then(|v| integer(v).ok())
            } else {
                None
            }
        };
        Ok(Self {
            seconds: fields(&stat("cpu.stat")?, "usage_usec")? as f64 / 1e6,
            memory,
            pids: integer(&stat("pids.current")?)?,
            network: [
                optional("IPAccounting", "IPIngressBytes"),
                optional("IPAccounting", "IPEgressBytes"),
            ],
            disk: [
                optional("IOAccounting", "IOReadBytes"),
                optional("IOAccounting", "IOWriteBytes"),
            ],
            path,
        })
    }
}
fn optional(p: &Path) -> Result<Option<String>> {
    match read(p) {
        Ok(v) => Ok(Some(v)),
        Err(e)
            if e.downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
        {
            Ok(None)
        }
        Err(e) => Err(e),
    }
}
pub(super) struct Limits {
    pub cores: f64,
    pub memory: Option<u128>,
    allowed: Cpus,
}
pub(super) fn limits(root: &Path, units: &[Unit], online: &Cpus) -> Result<Limits> {
    // A slice can cap a group of services together. Sum disjoint children before
    // applying their parent's limits so a shared quota is counted once.
    let paths: Vec<_> = units.iter().map(|u| u.path.as_path()).collect();
    if paths.is_empty()
        || paths.iter().enumerate().any(|(i, p)| {
            paths
                .iter()
                .enumerate()
                .any(|(j, q)| i != j && p.starts_with(q))
        })
    {
        return Err("overlapping_cgroups".into());
    }
    let values = walk(root, &paths, online)?;
    if values.cores <= 0.0 {
        return Err("no_cpu_capacity".into());
    }
    Ok(values)
}
fn walk(node: &Path, leaves: &[&Path], online: &Cpus) -> Result<Limits> {
    let mut allowed = match optional(&node.join("cpuset.cpus.effective"))? {
        Some(s) if !s.is_empty() => online.intersection(&cpus(&s)?).copied().collect(),
        _ => online.clone(),
    };
    let mut cpu = f64::INFINITY;
    if let Some(quota) = optional(&node.join("cpu.max"))? {
        let mut q = quota.split_whitespace();
        let amount = q.next().ok_or("missing_cpu_quota")?;
        let period = integer(q.next().ok_or("missing_cpu_period")?)?;
        if period == 0 || q.next().is_some() {
            return Err("invalid_cpu_quota".into());
        }
        if amount != "max" {
            cpu = integer(amount)? as f64 / period as f64
        }
    }
    let mut memory = optional(&node.join("memory.max"))?
        .filter(|v| v != "max")
        .as_deref()
        .map(integer)
        .transpose()?;
    if !leaves.contains(&node) {
        let mut subtrees = BTreeMap::<_, Vec<&Path>>::new();
        for path in leaves {
            let child = path
                .strip_prefix(node)?
                .components()
                .next()
                .ok_or("invalid_cgroup_path")?;
            subtrees.entry(node.join(child)).or_default().push(*path);
        }
        let mut union = Cpus::new();
        let mut cores = 0.;
        let mut subtotal = Some(0u128);
        for (child, paths) in subtrees {
            let bound = walk(&child, &paths, &allowed)?;
            union.extend(bound.allowed);
            cores += bound.cores;
            subtotal = subtotal.zip(bound.memory).map(|(a, b)| a + b);
        }
        cpu = cpu.min(cores);
        memory = memory.into_iter().chain(subtotal).min();
        allowed = union;
    }
    Ok(Limits {
        cores: cpu.min(allowed.len() as f64),
        memory,
        allowed,
    })
}
