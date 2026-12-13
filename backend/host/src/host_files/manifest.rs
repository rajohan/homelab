//! One catalog definition for the installed tool and the dashboard build.
use super::table;

/// How a file reaches the host.
pub(super) enum Rollout {
    /// Written by every `--apply`.
    Plain,
    /// Written by every `--apply` once `check` accepts the new content (`{}` is its path).
    /// `unit` is reloaded if supported. Other active units wait for a reviewed restart.
    Checked {
        check: &'static [&'static str],
        unit: &'static str,
    },
    /// Firewall, SSH, sudo and database access. Never written by `--apply`: an operator
    /// applies one such file at a time, and the previous content is kept for `--restore`.
    /// `check`, when not empty, has to accept the new content first.
    Guarded { check: &'static [&'static str] },
}

pub(super) struct Entry {
    pub(super) path: &'static str,
    pub(super) mode: u32,
    pub(super) group: &'static str,
    pub(super) hosts: &'static [&'static str],
    pub(super) body: &'static [u8],
    pub(super) rollout: Rollout,
}

/// Identify the desired files of this host without transmitting their content.
pub(crate) fn catalog(host: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(env!("CARGO_PKG_VERSION"));
    hash.update([0]);
    hash.update(host);
    hash.update([0]);
    for entry in table::FILES
        .iter()
        .filter(|entry| entry.hosts.contains(&host))
    {
        hash.update([1]);
        hash.update(entry.mode.to_be_bytes());
        let (kind, unit, checks) = match entry.rollout {
            Rollout::Plain => (0u8, "", &[][..]),
            Rollout::Checked { check, unit } => (1, unit, check),
            Rollout::Guarded { check } => (2, "", check),
        };
        hash.update([kind]);
        hash.update((checks.len() as u64).to_be_bytes());
        for bytes in [
            entry.path.as_bytes(),
            entry.group.as_bytes(),
            entry.body,
            unit.as_bytes(),
        ]
        .into_iter()
        .chain(checks.iter().map(|value| value.as_bytes()))
        {
            hash.update((bytes.len() as u64).to_be_bytes());
            hash.update(bytes);
        }
    }
    for (path, hosts) in table::RETIRED {
        if hosts.contains(&host) {
            hash.update([2]);
            hash.update((path.len() as u64).to_be_bytes());
            hash.update(path);
        }
    }
    hex::encode(hash.finalize())
}
