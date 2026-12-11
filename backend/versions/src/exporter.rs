//! The PVE exporter's Python environment on monitor follows
//! `deploy/monitoring/pve-exporter/requirements.txt`, which pins every package with its
//! hashes and which Dependabot keeps current. An environment's label is the exporter's
//! version, `+` and the start of a SHA-256 over all its packages, so the environment a
//! host reports equals the lock's label only when every package matches.
use sha2::{Digest, Sha256};

/// The lock, as pip-compile wrote it.
pub const LOCK: &str =
    include_str!("../../../deploy/monitoring/pve-exporter/requirements.txt");
const EXPORTER: &str = "prometheus-pve-exporter";

/// A distribution name in its normalized form: lowercase, with every run of `-`, `_` and
/// `.` as one `-`.
pub fn normalize(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut separator = false;
    for c in name.chars() {
        if matches!(c, '-' | '_' | '.') {
            separator = true;
            continue;
        }
        if separator && !out.is_empty() {
            out.push('-');
        }
        separator = false;
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// The label of an environment with these packages, or `None` when a name repeats or the
/// exporter is missing.
pub fn label<'a>(
    packages: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Option<String> {
    let mut rows = packages
        .into_iter()
        .map(|(name, version)| (normalize(name), version))
        .collect::<Vec<_>>();
    rows.sort_unstable();
    if rows.windows(2).any(|w| w[0].0 == w[1].0) {
        return None;
    }
    let version = rows.iter().find(|(name, _)| name == EXPORTER)?.1;
    let mut digest = Sha256::new();
    for (name, version) in &rows {
        digest.update(format!("{name}=={version}\n"));
    }
    Some(format!(
        "{version}+{}",
        &hex::encode(digest.finalize())[..8]
    ))
}

/// The packages the lock pins, by name and version. `None` when a line is not a plain
/// pin, such as one with an environment marker.
pub fn locked() -> Option<Vec<(&'static str, &'static str)>> {
    let valid = |s: &str, extra: &[u8]| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || extra.contains(&b))
    };
    let mut rows = Vec::new();
    for line in LOCK.lines() {
        if line.is_empty() || line.starts_with([' ', '#']) {
            continue;
        }
        let (name, version) = line.strip_suffix('\\')?.trim_end().split_once("==")?;
        if !valid(name, b"-_.") || !valid(version, b".+!") {
            return None;
        }
        rows.push((name, version));
    }
    Some(rows)
}

/// The lock's label.
pub fn available() -> Option<String> {
    label(locked()?)
}
