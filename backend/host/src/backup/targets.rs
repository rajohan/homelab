/// Backup groups on PBS and their task labels, in the order the metrics are written.
pub(crate) const PBS_BACKUPS: [(&str, &str); 12] = [
    ("pve-backups:vm/100", "pbs-vm-100"),
    ("pve-backups:vm/101", "pbs-vm-101"),
    ("pve-backups:ct/102", "pbs-ct-102"),
    ("pve-backups:vm/103", "pbs-vm-103"),
    ("pve-backups:vm/104", "pbs-vm-104"),
    ("pve-backups:vm/105", "pbs-vm-105"),
    ("pve-backups:host/pve", "pbs-host-pve"),
    ("pve-backups:host/sentinel", "pbs-host-sentinel"),
    ("pve-backups:vm/106", "pbs-vm-106"),
    ("pve-backups:vm/107", "pbs-vm-107"),
    ("pve-backups:vm/108", "pbs-vm-108"),
    ("pve-backups:vm/109", "pbs-vm-109"),
];

pub(crate) fn segment(s: &str) -> bool {
    s.as_bytes()
        .first()
        .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
}

/// A control names one existing root-namespace group. The worker and host
/// both validate the operation. Neither accepts a command, path or endpoint.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Operation {
    Backup,
    BackupProtected,
    Verify,
    Protect,
    Unprotect,
}

impl Operation {
    pub(crate) fn creates(self) -> bool {
        matches!(self, Self::Backup | Self::BackupProtected)
    }

    pub(crate) fn host(self, group: &str) -> Option<&'static str> {
        let (kind, id) = group.split_once('/')?;
        if !matches!(kind, "vm" | "ct" | "host") || id.len() > 100 || !segment(id) {
            return None;
        }
        if !self.creates() {
            return Some("pbs");
        }
        // Retired or unknown groups still have copies. They are never backup sources.
        let key = format!("pve-backups:{group}");
        if !PBS_BACKUPS.iter().any(|(known, _)| *known == key) {
            return None;
        }
        match (kind, id, self) {
            ("vm" | "ct", _, _) => Some("pve"),
            ("host", "pve", Self::Backup) => Some("pve"),
            ("host", "sentinel", Self::Backup) => Some("sentinel"),
            _ => None,
        }
    }
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Control {
    pub operation: Operation,
    pub group: String,
    pub time: i64,
}
