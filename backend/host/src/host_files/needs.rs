//! What a host needs besides its files before the units of a release can start: the
//! accounts and directories Homelab itself created by hand on each host, as they were
//! found there. `homelab-host bootstrap` creates what is missing on a rebuilt host.

pub(super) const ALL: &[&str] = &[
    "adguard",
    "db",
    "edge",
    "main",
    "mesh",
    "monitor",
    "nas",
    "nextcloud",
    "pbs",
    "pve",
    "sentinel",
];

/// A group without an account of its own.
pub(super) const GROUPS: &[(&str, &[&str])] = &[("code-workspaces", &["main"])];

/// A system account with a group of the same name. Accounts that a package creates
/// (`nut`, `grafana`, `postgres`) and the operator's own account are not listed.
pub(super) struct Account {
    pub(super) name: &'static str,
    pub(super) hosts: &'static [&'static str],
    pub(super) home: &'static str,
    pub(super) shell: &'static str,
    /// Supplementary groups.
    pub(super) groups: &'static [&'static str],
}

const NOLOGIN: &str = "/usr/sbin/nologin";
const NONE: &str = "/nonexistent";

const fn service(
    name: &'static str,
    hosts: &'static [&'static str],
    home: &'static str,
) -> Account {
    Account {
        name,
        hosts,
        home,
        shell: NOLOGIN,
        groups: &[],
    }
}

pub(super) const ACCOUNTS: &[Account] = &[
    Account {
        name: "alloy",
        hosts: ALL,
        home: "/var/lib/alloy",
        shell: NOLOGIN,
        groups: &["adm", "systemd-journal"],
    },
    service("node-exporter", ALL, NONE),
    // The dashboard worker connects as this account; its keys are a guarded host file.
    Account {
        name: "homelab-updater",
        hosts: ALL,
        home: "/var/lib/homelab-updater",
        shell: "/bin/sh",
        groups: &[],
    },
    service("alertmanager", &["monitor"], NONE),
    service("blackbox-exporter", &["monitor"], NONE),
    service("loki", &["monitor"], "/var/lib/loki"),
    service("prometheus", &["monitor"], NONE),
    service("victoriametrics", &["monitor"], NONE),
    service("vmalert", &["monitor"], NONE),
    service("homelab-pgbouncer", &["db"], NONE),
    service("pgadmin", &["db"], "/var/lib/pgadmin"),
    service("traefik", &["edge"], "/var/lib/homelab-edge"),
    service("homelab-docker-access", &["main"], NONE),
    Account {
        name: "code-server",
        hosts: &["main"],
        home: "/srv/appdata/code-server",
        shell: "/bin/bash",
        groups: &["code-workspaces"],
    },
    service("homelab-https", &["pbs", "pve"], "/"),
    // The recovery archives arrive over SSH with a forced command.
    Account {
        name: "pve-recovery",
        hosts: &["sentinel"],
        home: "/var/lib/pve-recovery",
        shell: "/bin/sh",
        groups: &[],
    },
    Account {
        name: "pbs-recovery",
        hosts: &["sentinel"],
        home: "/var/lib/pbs-recovery",
        shell: "/bin/sh",
        groups: &[],
    },
];

/// A directory that no unit creates by itself. Listed parent first.
pub(super) struct Directory {
    pub(super) path: &'static str,
    pub(super) owner: &'static str,
    pub(super) group: &'static str,
    pub(super) mode: u32,
    pub(super) hosts: &'static [&'static str],
}

const fn dir(
    path: &'static str,
    owner: &'static str,
    group: &'static str,
    mode: u32,
    hosts: &'static [&'static str],
) -> Directory {
    Directory {
        path,
        owner,
        group,
        mode,
        hosts,
    }
}

pub(super) const DIRECTORIES: &[Directory] = &[
    // maintenance-submit creates the private journal under this trusted parent.
    dir("/var/lib/homelab-dashboard", "root", "root", 0o700, ALL),
    dir("/etc/alloy", "root", "alloy", 0o750, ALL),
    dir("/var/lib/node_exporter", "root", "root", 0o755, ALL),
    dir(
        "/var/lib/node_exporter/textfile_collector",
        "node-exporter",
        "node-exporter",
        0o755,
        &[
            "adguard",
            "edge",
            "main",
            "mesh",
            "monitor",
            "nas",
            "nextcloud",
        ],
    ),
    dir(
        "/var/lib/node_exporter/textfile_collector",
        "root",
        "root",
        0o755,
        &["db", "pbs", "pve", "sentinel"],
    ),
    dir("/var/lib/homelab-updater", "root", "root", 0o755, ALL),
    dir("/var/lib/homelab-updater/.ssh", "root", "root", 0o711, ALL),
    dir(
        "/etc/homelab-certificates",
        "root",
        "root",
        0o700,
        &[
            "adguard", "db", "edge", "main", "monitor", "pbs", "pve", "sentinel",
        ],
    ),
    dir(
        "/var/lib/homelab-certificates",
        "root",
        "root",
        0o700,
        &["edge"],
    ),
    dir(
        "/var/lib/homelab-monitoring",
        "root",
        "root",
        0o700,
        &["monitor", "pbs", "pve", "sentinel"],
    ),
    dir(
        "/var/lib/alertmanager",
        "alertmanager",
        "alertmanager",
        0o750,
        &["monitor"],
    ),
    dir(
        "/var/lib/victoriametrics",
        "victoriametrics",
        "victoriametrics",
        0o750,
        &["monitor"],
    ),
    dir("/var/lib/homelab-pg-dumps", "root", "root", 0o700, &["db"]),
    dir("/etc/adguardhome-sync", "root", "root", 0o700, &["adguard"]),
    dir("/var/lib/pgadmin", "pgadmin", "pgadmin", 0o750, &["db"]),
    dir("/var/log/pgadmin", "pgadmin", "pgadmin", 0o750, &["db"]),
    dir(
        "/var/lib/homelab-edge",
        "traefik",
        "traefik",
        0o700,
        &["edge"],
    ),
    // Setgid, so Traefik's access log gets the group Alloy reads it with.
    dir("/var/log/traefik-edge", "traefik", "adm", 0o2750, &["edge"]),
    dir(
        "/var/spool/homelab-stack-pins",
        "rajohan",
        "rajohan",
        0o750,
        &["main"],
    ),
    dir(
        "/var/lib/pve-recovery",
        "root",
        "pve-recovery",
        0o750,
        &["sentinel"],
    ),
    dir(
        "/var/lib/pve-recovery/.ssh",
        "root",
        "pve-recovery",
        0o750,
        &["sentinel"],
    ),
    dir(
        "/var/lib/pve-recovery/archives",
        "pve-recovery",
        "pve-recovery",
        0o700,
        &["sentinel"],
    ),
    dir(
        "/var/lib/pbs-recovery",
        "root",
        "pbs-recovery",
        0o750,
        &["sentinel"],
    ),
    dir(
        "/var/lib/pbs-recovery/.ssh",
        "root",
        "pbs-recovery",
        0o750,
        &["sentinel"],
    ),
    dir(
        "/var/lib/pbs-recovery/archives",
        "pbs-recovery",
        "pbs-recovery",
        0o700,
        &["sentinel"],
    ),
];

pub(super) const COMPUTER_LINK: &str = "/etc/nginx/sites-enabled/mira-computer-https";

/// Links from the path a service reads to its configuration.
pub(super) const LINKS: &[(&str, &str, &[&str])] = &[
    (
        "/etc/adguardhome-sync/config.yaml",
        "/run/homelab-secrets/adguard-sync.yml",
        &["adguard"],
    ),
    (COMPUTER_LINK, super::table::COMPUTER_SITE, &["main"]),
];

/// A file of a package that is moved aside so a link to a host file takes its place.
pub(super) struct Diversion {
    pub(super) path: &'static str,
    pub(super) aside: &'static str,
    pub(super) link: &'static str,
    pub(super) hosts: &'static [&'static str],
}

/// Sentinel runs its own script at the end of a shutdown, which calls the NUT package's
/// script and then waits for the UPS.
pub(super) const DIVERSIONS: &[Diversion] = &[Diversion {
    path: "/usr/lib/systemd/system-shutdown/nutshutdown",
    aside: "/usr/lib/nut/nutshutdown.distrib",
    link: "/usr/local/sbin/nut-shutdown-local",
    hosts: &["sentinel"],
}];

/// Programs that the host tool's scheduled verbs start themselves, so no unit names
/// them: Doppler for the secrets and the update inventory, the backup client for
/// `pve-backup`, Docker for the application checks, the GitHub CLI for the stack pins.
/// Not a full inventory either.
pub(super) const PROGRAMS: &[(&str, &[&str])] = &[
    ("/usr/bin/doppler", ALL),
    ("/usr/bin/nordvpn", &["mesh", "sentinel"]),
    ("/usr/bin/systemd-run", ALL),
    ("/usr/sbin/needrestart", ALL),
    ("/usr/bin/ss", ALL),
    ("/usr/bin/curl", ALL),
    ("/usr/sbin/upsmon", &["pve", "sentinel"]),
    ("/usr/sbin/upssched", &["sentinel"]),
    ("/usr/sbin/qm", &["pve"]),
    ("/usr/bin/proxmox-backup-client", &["pve"]),
    // The PVE export snapshots pmxcfs and records storage and boot metadata.
    ("/usr/bin/mountpoint", &["pve"]),
    ("/usr/bin/sqlite3", &["pve"]),
    ("/usr/bin/pveversion", &["pve"]),
    ("/usr/sbin/proxmox-boot-tool", &["pve"]),
    ("/usr/bin/lsblk", &["pve"]),
    ("/usr/sbin/zpool", &["pve"]),
    ("/usr/sbin/zfs", &["pve"]),
    ("/usr/bin/dpkg", &["pve"]),
    // Sentinel checks each compressed export before accepting it.
    ("/usr/bin/tar", &["pbs", "pve", "sentinel"]),
    ("/usr/bin/gzip", &["pbs", "pve", "sentinel"]),
    ("/usr/bin/docker", &["edge", "main"]),
    ("/usr/bin/psql", &["db"]),
    ("/usr/bin/pg_dump", &["db", "edge", "main", "nextcloud"]),
    ("/usr/bin/pg_dumpall", &["db"]),
    ("/usr/bin/pg_restore", &["db", "edge", "main", "nextcloud"]),
    ("/usr/lib/postgresql/19/bin/postgres", &["db"]),
    ("/usr/sbin/runuser", ALL),
    (
        "/usr/bin/openssl",
        &["db", "adguard", "main", "monitor", "pbs", "pve", "sentinel"],
    ),
    ("/usr/bin/ssh", &["edge", "pbs", "pve"]),
    ("/usr/local/bin/gh", &["main"]),
];

pub(super) const COMPUTER_CERT: [&str; 2] = [
    "/etc/letsencrypt/live/code.home.rajohan.no/fullchain.pem",
    "/etc/letsencrypt/live/code.home.rajohan.no/privkey.pem",
];

// One previously approved Terminal identity per server. Recovery also covers
// the SSH app reached through the PVE guest agent.
pub(super) const SSH_ACCESS: &str = "/etc/homelab-ssh-access.json";
pub(super) const HA_SSH_ACCESS: &str = "/etc/homelab-ha-ssh-access.json";

/// External inputs for the host tool and deployed services. Check for missing paths
/// without reading credentials. Directory presence cannot prove its contents or access.
pub(super) const SECRETS: &[(&str, &[&str])] = &[
    (COMPUTER_CERT[0], &["main"]),
    (COMPUTER_CERT[1], &["main"]),
    ("/etc/homelab-secrets/doppler.token", ALL),
    // NUT monitor credentials are local. Restore PVE's shutdown policy with them.
    ("/etc/nut/upsmon.conf", &["pve", "sentinel"]),
    ("/etc/nut/upsd.users", &["sentinel"]),
    // Restore approved policies separately. A file placement never grants restart authority.
    (crate::maintenance::LOCAL_AUTHORITY, ALL),
    (crate::maintenance::AUTHORITY, &["pve"]),
    (crate::maintenance::HA_AUTHORITY, &["pve"]),
    (SSH_ACCESS, ALL),
    (HA_SSH_ACCESS, &["pve"]),
    // Host-specific settings that only an operator has.
    ("/etc/homelab-database/backup.json", &["db"]),
    ("/etc/homelab-database/plan.json", &["db"]),
    ("/etc/homelab-database/userlist.txt", &["db"]),
    ("/etc/homelab-database/tls/fullchain.pem", &["db"]),
    ("/etc/homelab-database/tls/privkey.pem", &["db"]),
    ("/var/lib/homelab-pg-dumps/.owner", &["db"]),
    ("/etc/homelab-updates/inventory.json", &["main"]),
    // Bind sources on Main. Worker identities are materialized separately from Doppler.
    ("/etc/homelab-dashboard/update-known-hosts", &["main"]),
    ("/etc/homelab-mira/runtime.json", &["main"]),
    ("/etc/homelab-mira/browser.json", &["main"]),
    ("/etc/homelab-mira/code.json", &["main"]),
    ("/etc/homelab-mira/operations.json", &["main"]),
    ("/var/lib/homelab-mira/operations", &["main"]),
    ("/etc/homelab-terminal/terminal.json", &["main"]),
    ("/etc/homelab-terminal/keys", &["main"]),
    ("/etc/code-server/config.yaml", &["main"]),
    ("/etc/cloudflared/mira.token", &["main"]),
    // The account's home is application data, restored from a backup with its content.
    ("/srv/appdata/code-server", &["main"]),
    ("/etc/homelab-edge/secrets/cloudflare-dns-token", &["edge"]),
    ("/var/lib/homelab-edge/acme.json", &["edge"]),
    // What the certificate distributor reads: its recipients, its key and their host keys.
    ("/etc/homelab-certificates/targets.json", &["edge"]),
    ("/etc/homelab-certificates/id_ed25519", &["edge"]),
    ("/etc/homelab-certificates/known_hosts", &["edge"]),
    // What a certificate recipient reads: where its copy goes and what to reload.
    (
        "/etc/homelab-certificates/receiver.json",
        &["adguard", "db", "main", "monitor", "pbs", "pve", "sentinel"],
    ),
    ("/etc/proxmox-backup/pve-token", &["pve"]),
    ("/etc/proxmox-backup/sentinel-token", &["sentinel"]),
    ("/root/.ssh/id_ed25519_pve_recovery", &["pve"]),
    // The recovery export checks Sentinel's host key against root's own file.
    ("/root/.ssh/known_hosts", &["pve"]),
    ("/root/.ssh/id_ed25519_pbs_recovery", &["pbs"]),
    ("/root/.ssh/known_hosts_pbs_recovery", &["pbs"]),
];
