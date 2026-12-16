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
