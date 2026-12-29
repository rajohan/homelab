// One row per file and per set of hosts that share its content.
use super::{Entry, Rollout};

pub(super) const COMPUTER_SITE: &str = "/etc/nginx/sites-available/mira-computer-https";
pub(super) const COMPUTER_PEERS: &str = "/etc/nginx/conf.d/mira-computer.conf";
pub(super) const HUB_SIGNINS: &str =
    "/etc/crowdsec/hub/scenarios/crowdsecurity/http-generic-bf.yaml";

// Both fragments form one nginx http context. Validate and reload them together.
const COMPUTER_PROXY: Rollout = Rollout::Checked {
    check: &["/usr/sbin/nginx", "-q", "-t", "-c", "{}"],
    unit: "nginx.service",
};

// These services require homelab-secrets and start after it.
// pgAdmin also needs its own sandbox settings and keeps a separate file.
const fn requires_secrets(path: &'static str, hosts: &'static [&'static str]) -> Entry {
    Entry {
        path,
        mode: 0o644,
        group: "root",
        hosts,
        body: include_bytes!("../../files/all/etc/systemd/system/requires-secrets.conf"),
        rollout: Rollout::Plain,
    }
}

// The spare adapter on these guests has no carrier and stays in "configuring".
const fn apt_network(path: &'static str) -> Entry {
    Entry {
        path,
        mode: 0o644,
        group: "root",
        hosts: &["db", "main", "mesh", "monitor", "nas", "nextcloud"],
        body: include_bytes!("../../files/all/etc/systemd/system/apt-network-ready.conf"),
        rollout: Rollout::Plain,
    }
}

// CrowdSec on Edge reads these at start and on reload. Its unit tests the configuration
// before either, so a file CrowdSec rejects leaves the running detection as it was.
const fn crowdsec(path: &'static str, body: &'static [u8]) -> Entry {
    Entry {
        path,
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body,
        rollout: Rollout::Checked {
            check: &[],
            unit: "crowdsec.service",
        },
    }
}

// The units that detect on Edge and keep its block route, and the files around them. The
// route file itself is not a host file: the host tool writes it while Block is on and
// removes it in Observe. Nor is the drop-in that opens CrowdSec's unit to the network,
// which exists only while an operator has CrowdSec registered with its Central API.
const fn edge_security(path: &'static str, body: &'static [u8]) -> Entry {
    Entry {
        path,
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body,
        rollout: Rollout::Plain,
    }
}

// Assemble a single file at compile time. Validate the complete configuration
// on the host before replacing it, including any extra sources.
macro_rules! alloy {
    ($host:literal $(, $extra:literal)*) => {
        Entry {
            path: "/etc/alloy/config.alloy",
            mode: 0o644,
            group: "root",
            hosts: &[$host],
            body: concat!(
                include_str!(concat!("../../files/", $host, "/etc/alloy/journal.alloy")),
                "\n",
                include_str!("../../files/all/etc/alloy/output.alloy"),
                $(
                    "\n",
                    include_str!(concat!("../../files/", $host, "/etc/alloy/", $extra, ".alloy")),
                )*
            ).as_bytes(),
            rollout: Rollout::Checked {
                check: &["/usr/local/libexec/homelab-logging/alloy", "validate", "{}"],
                unit: "alloy.service",
            },
        }
    };
}

pub(super) const FILES: &[Entry] = &[
    Entry {
        path: "/etc/homelab-monitoring/monitor-access.nft",
        mode: 0o644,
        group: "root",
        hosts: &[
            "adguard",
            "db",
            "edge",
            "main",
            "mesh",
            "nas",
            "nextcloud",
            "pbs",
            "sentinel",
        ],
        body: include_bytes!(
            "../../files/adguard+db+edge+main+mesh+nas+nextcloud+pbs+sentinel/etc/homelab-monitoring/monitor-access.nft"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab-monitoring/monitor-access.nft",
        mode: 0o644,
        group: "root",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/monitor/etc/homelab-monitoring/monitor-access.nft"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab-monitoring/monitor-access.nft",
        mode: 0o644,
        group: "root",
        hosts: &["pve"],
        body: include_bytes!("../../files/pve/etc/homelab-monitoring/monitor-access.nft"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/AdGuardHome.service.d/web-access.conf",
        mode: 0o644,
        group: "root",
        hosts: &["adguard", "sentinel"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/AdGuardHome.service.d/web-access.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/adguard-web-access.service",
        mode: 0o644,
        group: "root",
        hosts: &["adguard", "sentinel"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/adguard-web-access.service"
        ),
        rollout: Rollout::Plain,
    },
    requires_secrets(
        "/etc/systemd/system/adguardhome-sync.service.d/homelab-secrets.conf",
        &["adguard"],
    ),
    requires_secrets(
        "/etc/systemd/system/alertmanager.service.d/homelab-secrets.conf",
        &["monitor"],
    ),
    Entry {
        path: "/etc/systemd/system/alloy.service",
        mode: 0o644,
        group: "root",
        hosts: &[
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
        ],
        body: include_bytes!("../../files/all/etc/systemd/system/alloy.service"),
        rollout: Rollout::Plain,
    },
    requires_secrets(
        "/etc/systemd/system/alloy.service.d/homelab-secrets.conf",
        &[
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
        ],
    ),
    requires_secrets(
        "/etc/systemd/system/grafana-server.service.d/homelab-secrets.conf",
        &["monitor"],
    ),
    Entry {
        path: "/etc/systemd/system/homelab-host-files.service",
        mode: 0o644,
        group: "root",
        hosts: &[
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
        ],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-host-files.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-host-files.timer",
        mode: 0o644,
        group: "root",
        hosts: &[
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
        ],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-host-files.timer"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-https.socket",
        mode: 0o644,
        group: "root",
        hosts: &["pve"],
        body: include_bytes!("../../files/pve/etc/systemd/system/homelab-https.socket"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-https.socket",
        mode: 0o644,
        group: "root",
        hosts: &["pbs"],
        body: include_bytes!("../../files/pbs/etc/systemd/system/homelab-https.socket"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/loki.service",
        mode: 0o644,
        group: "root",
        hosts: &["monitor"],
        body: include_bytes!("../../files/all/etc/systemd/system/loki.service"),
        rollout: Rollout::Plain,
    },
    requires_secrets(
        "/etc/systemd/system/nextcloud-cron.service.d/homelab-secrets.conf",
        &["nextcloud"],
    ),
    requires_secrets(
        "/etc/systemd/system/nextcloud-shared-scan.service.d/homelab-secrets.conf",
        &["nextcloud"],
    ),
    requires_secrets(
        "/etc/systemd/system/php8.4-fpm.service.d/homelab-secrets.conf",
        &["nextcloud"],
    ),
    Entry {
        path: "/etc/systemd/system/pve-exporter.service",
        mode: 0o644,
        group: "root",
        hosts: &["monitor"],
        body: include_bytes!("../../files/all/etc/systemd/system/pve-exporter.service"),
        rollout: Rollout::Plain,
    },
    requires_secrets(
        "/etc/systemd/system/pve-exporter.service.d/homelab-secrets.conf",
        &["monitor"],
    ),
    Entry {
        path: "/etc/systemd/system/smartctl-exporter.service",
        mode: 0o644,
        group: "root",
        hosts: &["pve"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/smartctl-exporter.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/traefik-edge.service",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!("../../files/all/etc/systemd/system/traefik-edge.service"),
        rollout: Rollout::Plain,
    },
    requires_secrets(
        "/etc/systemd/system/traefik-edge.service.d/homelab-secrets.conf",
        &["edge"],
    ),
    Entry {
        path: "/etc/systemd/system/traefik-edge.service.d/identity.conf",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/edge/etc/systemd/system/traefik-edge.service.d/identity.conf"
        ),
        // Switches which identity configuration the ingress reads.
        rollout: Rollout::Guarded { check: &[] },
    },
    Entry {
        path: "/etc/systemd/system/traefik-edge.service.d/private.conf",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/traefik-edge.service.d/private.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-app-health.service",
        mode: 0o644,
        group: "root",
        hosts: &["edge", "main"],
        body: include_bytes!(
            "../../files/edge+main/etc/systemd/system/homelab-app-health.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-app-health.service",
        mode: 0o644,
        group: "root",
        hosts: &["db"],
        body: include_bytes!(
            "../../files/db/etc/systemd/system/homelab-app-health.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-app-health.service",
        mode: 0o644,
        group: "root",
        hosts: &["nas", "nextcloud"],
        body: include_bytes!(
            "../../files/nas+nextcloud/etc/systemd/system/homelab-app-health.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-app-health.service.d/docker-access.conf",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-app-health.service.d/docker-access.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-app-health.timer",
        mode: 0o644,
        group: "root",
        hosts: &["db", "edge", "main"],
        body: include_bytes!(
            "../../files/db+edge+main/etc/systemd/system/homelab-app-health.timer"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-app-health.timer",
        mode: 0o644,
        group: "root",
        hosts: &["nas", "nextcloud"],
        body: include_bytes!(
            "../../files/nas+nextcloud/etc/systemd/system/homelab-app-health.timer"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-auth.service",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!("../../files/all/etc/systemd/system/homelab-auth.service"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-build-cache-cleanup.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-build-cache-cleanup.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-build-cache-cleanup.timer",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-build-cache-cleanup.timer"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-certificates.service",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-certificates.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-certificates.timer",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-certificates.timer"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-container-resources.service",
        mode: 0o644,
        group: "root",
        hosts: &["edge", "main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-container-resources.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-container-resources.timer",
        mode: 0o644,
        group: "root",
        hosts: &["edge", "main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-container-resources.timer"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-container-routing.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/main/etc/systemd/system/homelab-container-routing.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-container-routing.service",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/edge/etc/systemd/system/homelab-container-routing.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-dashboard-backend.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-dashboard-backend.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-dashboard-worker.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-dashboard-worker.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-dashboard-worker.service.d/docker-access.conf",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-dashboard-worker.service.d/docker-access.conf"
        ),
        rollout: Rollout::Plain,
    },
    requires_secrets(
        "/etc/systemd/system/homelab-dashboard-worker.service.d/release-secrets.conf",
        &["main"],
    ),
    Entry {
        path: "/etc/systemd/system/homelab-dashboard.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-dashboard.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-dashboard.service.d/backend.conf",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-dashboard.service.d/backend.conf"
        ),
        rollout: Rollout::Plain,
    },
    requires_secrets(
        "/etc/systemd/system/homelab-dashboard.service.d/release-secrets.conf",
        &["main"],
    ),
    Entry {
        path: "/etc/systemd/system/homelab-database-backup-health.service",
        mode: 0o644,
        group: "root",
        hosts: &["db"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-database-backup-health.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-database-backup-health.timer",
        mode: 0o644,
        group: "root",
        hosts: &["db"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-database-backup-health.timer"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-database-extensions.service",
        mode: 0o644,
        group: "root",
        hosts: &["db"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-database-extensions.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-database-backup.service",
        mode: 0o644,
        group: "root",
        hosts: &["db"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-database-backup.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-database-backup.timer",
        mode: 0o644,
        group: "root",
        hosts: &["db"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-database-backup.timer"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-docker-access.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-docker-access.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-docker-image-cleanup.service",
        mode: 0o644,
        group: "root",
        hosts: &["edge", "main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-docker-image-cleanup.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-docker-image-cleanup.timer",
        mode: 0o644,
        group: "root",
        hosts: &["edge", "main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-docker-image-cleanup.timer"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-edge-ddns.service",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-edge-ddns.service"
        ),
        rollout: Rollout::Plain,
    },
    requires_secrets(
        "/etc/systemd/system/homelab-edge-ddns.service.d/homelab-secrets.conf",
        &["edge"],
    ),
    Entry {
        path: "/etc/systemd/system/homelab-edge-ddns.timer",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-edge-ddns.timer"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-edge-private.service",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-edge-private.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-https.service",
        mode: 0o644,
        group: "root",
        hosts: &["pve"],
        body: include_bytes!("../../files/pve/etc/systemd/system/homelab-https.service"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-https.service",
        mode: 0o644,
        group: "root",
        hosts: &["pbs"],
        body: include_bytes!("../../files/pbs/etc/systemd/system/homelab-https.service"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-log-canary.service",
        mode: 0o644,
        group: "root",
        hosts: &[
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
        ],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-log-canary.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-log-canary.timer",
        mode: 0o644,
        group: "root",
        hosts: &[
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
        ],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-log-canary.timer"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-log-delivery.service",
        mode: 0o644,
        group: "root",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-log-delivery.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-log-delivery.timer",
        mode: 0o644,
        group: "root",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-log-delivery.timer"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-mesh-forward.service",
        mode: 0o644,
        group: "root",
        hosts: &["sentinel"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-mesh-forward.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-meshnet-recovery.service",
        mode: 0o644,
        group: "root",
        hosts: &["mesh", "sentinel"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-meshnet-recovery.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-meshnet-recovery.timer",
        mode: 0o644,
        group: "root",
        hosts: &["mesh", "sentinel"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-meshnet-recovery.timer"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-mira-browser-host.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-mira-browser-host.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-mira-browser-proxy-a.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-mira-browser-proxy-a.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-mira-browser-proxy-b.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-mira-browser-proxy-b.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-mira-browser-proxy-c.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-mira-browser-proxy-c.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-mira-browser-proxy-d.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-mira-browser-proxy-d.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-mira-browser-proxy-e.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-mira-browser-proxy-e.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-mira-browser-proxy-f.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-mira-browser-proxy-f.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-mira-code-proxy.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-mira-code-proxy.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-mira-mail-tunnel.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-mira-mail-tunnel.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-mira.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!("../../files/all/etc/systemd/system/homelab-mira.service"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-monitor-access.service",
        mode: 0o644,
        group: "root",
        hosts: &["db", "edge"],
        body: include_bytes!(
            "../../files/db+edge/etc/systemd/system/homelab-monitor-access.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-monitor-access.service",
        mode: 0o644,
        group: "root",
        hosts: &[
            "adguard",
            "main",
            "mesh",
            "monitor",
            "nas",
            "nextcloud",
            "pbs",
            "pve",
            "sentinel",
        ],
        body: include_bytes!(
            "../../files/adguard+main+mesh+monitor+nas+nextcloud+pbs+pve+sentinel/etc/systemd/system/homelab-monitor-access.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-native-resources.service",
        mode: 0o644,
        group: "root",
        hosts: &["db", "nas", "nextcloud", "pve", "sentinel"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-native-resources.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-native-resources.service.d/health.conf",
        mode: 0o644,
        group: "root",
        hosts: &["pve", "sentinel"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-native-resources.service.d/health.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-native-resources.timer",
        mode: 0o644,
        group: "root",
        hosts: &["db", "nas", "nextcloud", "pve", "sentinel"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-native-resources.timer"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-pgadmin.service",
        mode: 0o644,
        group: "root",
        hosts: &["db"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-pgadmin.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-pgadmin.service.d/homelab-secrets.conf",
        mode: 0o644,
        group: "root",
        hosts: &["db"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-pgadmin.service.d/homelab-secrets.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-pgbouncer.service",
        mode: 0o644,
        group: "root",
        hosts: &["db"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-pgbouncer.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-secrets.service",
        mode: 0o644,
        group: "root",
        hosts: &[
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
        ],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-secrets.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-services-backends.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-services-backends.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-services-network-guard.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-services-network-guard.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-services-network-guard.timer",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-services-network-guard.timer"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-services.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-services.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-services.service.d/recovery.conf",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-services.service.d/recovery.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-stack-pins.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-stack-pins.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-stack-pins.timer",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-stack-pins.timer"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-storage-firewall.service",
        mode: 0o644,
        group: "root",
        hosts: &["nas", "nextcloud"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-storage-firewall.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-terminal-host.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-terminal-host.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-tools-backends.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-tools-backends.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-unifi-threats.service",
        mode: 0o644,
        group: "root",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/monitor/etc/systemd/system/homelab-unifi-threats.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/usr/sbin/policy-rc.d",
        mode: 0o755,
        group: "root",
        hosts: &["main"],
        body: include_bytes!("../../files/main/usr/sbin/policy-rc.d"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-container-shutdown.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-container-shutdown.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-tools.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!("../../files/all/etc/systemd/system/homelab-tools.service"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-update-inventory@.service",
        mode: 0o644,
        group: "root",
        hosts: &[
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
        ],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-update-inventory@.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-update-inventory@.service.d/30-retry.conf",
        mode: 0o644,
        group: "root",
        hosts: &[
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
        ],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-update-inventory@.service.d/30-retry.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-update-inventory@.timer",
        mode: 0o644,
        group: "root",
        hosts: &[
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
        ],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-update-inventory@.timer"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-update-inventory@mesh.service.d/20-refresh-metadata.conf",
        mode: 0o644,
        group: "root",
        hosts: &["mesh"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-update-inventory@mesh.service.d/20-refresh-metadata.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/host-health.service",
        mode: 0o644,
        group: "root",
        hosts: &["pbs", "pve", "sentinel"],
        body: include_bytes!("../../files/all/etc/systemd/system/host-health.service"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/host-health.timer",
        mode: 0o644,
        group: "root",
        hosts: &["pbs", "pve", "sentinel"],
        body: include_bytes!("../../files/all/etc/systemd/system/host-health.timer"),
        rollout: Rollout::Plain,
    },
    Entry {
        // systemd names the unit after the mount point, with its hyphen escaped.
        path: "/etc/systemd/system/mnt-datastore-pve\\x2dbackups.mount",
        mode: 0o644,
        group: "root",
        hosts: &["pbs"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/mnt-datastore-pve-backups.mount"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/monitor-doh.service",
        mode: 0o644,
        group: "root",
        hosts: &["monitor"],
        body: include_bytes!("../../files/all/etc/systemd/system/monitor-doh.service"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/monitor-doh.timer",
        mode: 0o644,
        group: "root",
        hosts: &["monitor"],
        body: include_bytes!("../../files/all/etc/systemd/system/monitor-doh.timer"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/nextcloud-backup-recover.service",
        mode: 0o644,
        group: "root",
        hosts: &["nextcloud"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/nextcloud-backup-recover.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/nextcloud-backup-recover.timer",
        mode: 0o644,
        group: "root",
        hosts: &["nextcloud"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/nextcloud-backup-recover.timer"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/pbs-recovery.service",
        mode: 0o644,
        group: "root",
        hosts: &["pbs"],
        body: include_bytes!("../../files/all/etc/systemd/system/pbs-recovery.service"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/pbs-recovery.timer",
        mode: 0o644,
        group: "root",
        hosts: &["pbs"],
        body: include_bytes!("../../files/all/etc/systemd/system/pbs-recovery.timer"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/pve-backup.service",
        mode: 0o644,
        group: "root",
        hosts: &["pve"],
        body: include_bytes!("../../files/all/etc/systemd/system/pve-backup.service"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/pve-backup.timer",
        mode: 0o644,
        group: "root",
        hosts: &["pve"],
        body: include_bytes!("../../files/all/etc/systemd/system/pve-backup.timer"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/sentinel-watch.service",
        mode: 0o644,
        group: "root",
        hosts: &["sentinel"],
        body: include_bytes!("../../files/all/etc/systemd/system/sentinel-watch.service"),
        rollout: Rollout::Plain,
    },
    requires_secrets(
        "/etc/systemd/system/sentinel-watch.service.d/homelab-secrets.conf",
        &["sentinel"],
    ),
    Entry {
        path: "/etc/systemd/system/sentinel-watch.timer",
        mode: 0o644,
        group: "root",
        hosts: &["sentinel"],
        body: include_bytes!("../../files/all/etc/systemd/system/sentinel-watch.timer"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/storage-detail.service",
        mode: 0o644,
        group: "root",
        hosts: &["pve", "sentinel"],
        body: include_bytes!("../../files/all/etc/systemd/system/storage-detail.service"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/storage-detail.timer",
        mode: 0o644,
        group: "root",
        hosts: &["pve", "sentinel"],
        body: include_bytes!("../../files/all/etc/systemd/system/storage-detail.timer"),
        rollout: Rollout::Plain,
    },
    requires_secrets(
        "/etc/systemd/system/victoriametrics.service.d/homelab-secrets.conf",
        &["monitor"],
    ),
    Entry {
        path: "/usr/local/lib/homelab-pgadmin/run_wsgi.py",
        mode: 0o644,
        group: "root",
        hosts: &["db"],
        body: include_bytes!("../../files/all/usr/local/lib/homelab-pgadmin/run_wsgi.py"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/usr/local/libexec/homelab-vzdump-hook",
        mode: 0o755,
        group: "root",
        hosts: &["pve"],
        body: include_bytes!("../../files/all/usr/local/libexec/homelab-vzdump-hook"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/usr/local/sbin/nut-shutdown-local",
        mode: 0o755,
        group: "root",
        hosts: &["sentinel"],
        body: include_bytes!("../../files/all/usr/local/sbin/nut-shutdown-local"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/usr/local/sbin/nut-upssched-handler",
        mode: 0o755,
        group: "root",
        hosts: &["sentinel"],
        body: include_bytes!("../../files/all/usr/local/sbin/nut-upssched-handler"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/adguard-web/web-access.nft",
        mode: 0o644,
        group: "root",
        hosts: &["adguard"],
        body: include_bytes!("../../files/adguard/etc/adguard-web/web-access.nft"),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/nft", "--check", "-f", "{}"],
        },
    },
    Entry {
        path: "/etc/adguard-web/web-access.nft",
        mode: 0o644,
        group: "root",
        hosts: &["sentinel"],
        body: include_bytes!("../../files/sentinel/etc/adguard-web/web-access.nft"),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/nft", "--check", "-f", "{}"],
        },
    },
    Entry {
        path: "/etc/alertmanager/alertmanager-live.yml",
        mode: 0o640,
        group: "alertmanager",
        hosts: &["monitor"],
        body: include_bytes!("../../files/all/etc/alertmanager/alertmanager.yml"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/alertmanager/alertmanager.yml",
        mode: 0o640,
        group: "alertmanager",
        hosts: &["monitor"],
        body: include_bytes!("../../files/all/etc/alertmanager/alertmanager.yml"),
        rollout: Rollout::Checked {
            check: &["/usr/local/bin/amtool", "check-config", "{}"],
            unit: "alertmanager.service",
        },
    },
    alloy!("adguard"),
    alloy!("pbs"),
    alloy!("nextcloud"),
    alloy!("nas"),
    alloy!("main", "compose"),
    alloy!("mesh"),
    alloy!("db"),
    alloy!("edge", "compose", "traefik-access"),
    alloy!("pve", "storage"),
    alloy!("monitor"),
    alloy!("sentinel", "storage"),
    Entry {
        path: "/etc/blackbox-exporter/blackbox.yml",
        mode: 0o640,
        group: "blackbox-exporter",
        hosts: &["monitor"],
        body: include_bytes!("../../files/all/etc/blackbox-exporter/blackbox.yml"),
        rollout: Rollout::Checked {
            check: &[
                "/usr/local/bin/blackbox_exporter",
                "--config.check",
                "--config.file={}",
            ],
            unit: "blackbox-exporter.service",
        },
    },
    Entry {
        path: "/etc/grafana/provisioning/dashboards/homelab.yml",
        mode: 0o640,
        group: "grafana",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/grafana/provisioning/dashboards/homelab.yml"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/grafana/provisioning/datasources/homelab.yml",
        mode: 0o640,
        group: "grafana",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/grafana/provisioning/datasources/homelab.yml"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab-auth/container-routing.nft",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!("../../files/all/etc/homelab-auth/container-routing.nft"),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/nft", "--check", "-f", "{}"],
        },
    },
    Entry {
        path: "/etc/homelab-dashboard/backend.nft",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!("../../files/all/etc/homelab-dashboard/backend.nft"),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/nft", "--check", "-f", "{}"],
        },
    },
    Entry {
        path: "/etc/homelab-dashboard/container-routing.nft",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/homelab-dashboard/container-routing.nft"
        ),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/nft", "--check", "-f", "{}"],
        },
    },
    Entry {
        path: "/etc/homelab-auth/run.sh",
        mode: 0o700,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!("../../files/all/etc/homelab-auth/run.sh"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab-auth/with-secrets.sh",
        mode: 0o700,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!("../../files/all/etc/homelab-auth/with-secrets.sh"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab-dashboard/run.sh",
        mode: 0o700,
        group: "root",
        hosts: &["main"],
        body: include_bytes!("../../files/all/etc/homelab-dashboard/run.sh"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab-dashboard/with-secrets.sh",
        mode: 0o700,
        group: "root",
        hosts: &["main"],
        body: include_bytes!("../../files/all/etc/homelab-dashboard/with-secrets.sh"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab-database/pgbouncer.ini",
        mode: 0o640,
        group: "homelab-pgbouncer",
        hosts: &["db"],
        body: include_bytes!("../../files/all/etc/homelab-database/pgbouncer.ini"),
        rollout: Rollout::Guarded { check: &[] },
    },
    Entry {
        path: "/etc/homelab-database/pgbouncer_hba.conf",
        mode: 0o640,
        group: "homelab-pgbouncer",
        hosts: &["db"],
        body: include_bytes!("../../files/all/etc/homelab-database/pgbouncer_hba.conf"),
        rollout: Rollout::Guarded { check: &[] },
    },
    Entry {
        path: "/etc/homelab-docker-access/nginx.conf",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!("../../files/all/etc/homelab-docker-access/nginx.conf"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab-edge-ddns.json",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!("../../files/all/etc/homelab-edge-ddns.json"),
        rollout: Rollout::Plain,
    },
    // Traefik watches this directory, so a changed route file takes effect without a restart.
    Entry {
        path: "/etc/homelab-edge/dynamic/aiostreams-jellyfin.yml",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/edge/etc/homelab-edge/dynamic/aiostreams-jellyfin.yml"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab-edge/dynamic/aiostreams-nzb-proxy.yml",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/edge/etc/homelab-edge/dynamic/aiostreams-nzb-proxy.yml"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab-edge/dynamic/cometnet.yml",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!("../../files/edge/etc/homelab-edge/dynamic/cometnet.yml"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab-edge/dynamic/edge-sources.yml",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/edge/etc/homelab-edge/dynamic/edge-sources.yml"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab-edge/dynamic/homelab-tools.yml",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/edge/etc/homelab-edge/dynamic/homelab-tools.yml"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab-edge/dynamic/homelab-update-ingress.yml",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/edge/etc/homelab-edge/dynamic/homelab-update-ingress.yml"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab-edge/dynamic/homelab-update-mcp.yml",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/edge/etc/homelab-edge/dynamic/homelab-update-mcp.yml"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab-edge/dynamic/hsts.yml",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!("../../files/edge/etc/homelab-edge/dynamic/hsts.yml"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab-edge/dynamic/nextcloud.yml",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!("../../files/edge/etc/homelab-edge/dynamic/nextcloud.yml"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab-edge/dynamic/private-apps.yml",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/edge/etc/homelab-edge/dynamic/private-apps.yml"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab-edge/private-ingress.nft",
        mode: 0o600,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!("../../files/all/etc/homelab-edge/private-ingress.nft"),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/nft", "--check", "-f", "{}"],
        },
    },
    Entry {
        path: "/etc/homelab-edge/release.json",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!("../../files/all/etc/homelab-edge/release.json"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab-edge/traefik.yml",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!("../../files/all/etc/homelab-edge/traefik.yml"),
        rollout: Rollout::Plain,
    },
    crowdsec(
        "/etc/crowdsec/config.yaml",
        include_bytes!("../../files/edge/etc/crowdsec/config.yaml"),
    ),
    crowdsec(
        "/etc/crowdsec/acquis.yaml",
        include_bytes!("../../files/edge/etc/crowdsec/acquis.yaml"),
    ),
    crowdsec(
        "/etc/crowdsec/profiles.yaml",
        include_bytes!("../../files/edge/etc/crowdsec/profiles.yaml"),
    ),
    crowdsec(
        "/etc/crowdsec/simulation.yaml",
        include_bytes!("../../files/edge/etc/crowdsec/simulation.yaml"),
    ),
    crowdsec(
        "/etc/crowdsec/hub/.index.json",
        include_bytes!("../../files/edge/etc/crowdsec/hub/.index.json"),
    ),
    crowdsec(
        HUB_SIGNINS,
        include_bytes!(
            "../../files/edge/etc/crowdsec/hub/scenarios/crowdsecurity/http-generic-bf.yaml"
        ),
    ),
    Entry {
        path: "/usr/share/doc/homelab-host/crowdsec-hub.LICENSE",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/edge/etc/crowdsec/hub/scenarios/crowdsecurity/LICENSE"
        ),
        rollout: Rollout::Plain,
    },
    crowdsec(
        "/etc/crowdsec/parsers/s01-parse/homelab-edge-access.yaml",
        include_bytes!(
            "../../files/edge/etc/crowdsec/parsers/s01-parse/homelab-edge-access.yaml"
        ),
    ),
    crowdsec(
        "/etc/crowdsec/parsers/s02-enrich/homelab-edge-internal.yaml",
        include_bytes!(
            "../../files/edge/etc/crowdsec/parsers/s02-enrich/homelab-edge-internal.yaml"
        ),
    ),
    crowdsec(
        "/etc/crowdsec/scenarios/homelab-edge-denied-burst.yaml",
        include_bytes!(
            "../../files/edge/etc/crowdsec/scenarios/homelab-edge-denied-burst.yaml"
        ),
    ),
    crowdsec(
        "/etc/crowdsec/scenarios/homelab-edge-missing-burst.yaml",
        include_bytes!(
            "../../files/edge/etc/crowdsec/scenarios/homelab-edge-missing-burst.yaml"
        ),
    ),
    crowdsec(
        "/etc/crowdsec/scenarios/homelab-auth-refused-signins.yaml",
        include_bytes!(
            "../../files/edge/etc/crowdsec/scenarios/homelab-auth-refused-signins.yaml"
        ),
    ),
    crowdsec(
        "/etc/crowdsec/scenarios/homelab-auth-signin-attempts.yaml",
        include_bytes!(
            "../../files/edge/etc/crowdsec/scenarios/homelab-auth-signin-attempts.yaml"
        ),
    ),
    crowdsec(
        "/etc/crowdsec/console.yaml",
        include_bytes!("../../files/edge/etc/crowdsec/console.yaml"),
    ),
    edge_security(
        "/etc/systemd/system/crowdsec.service",
        include_bytes!("../../files/edge/etc/systemd/system/crowdsec.service"),
    ),
    edge_security(
        "/etc/systemd/system/homelab-security-failsafe.service",
        include_bytes!(
            "../../files/edge/etc/systemd/system/homelab-security-failsafe.service"
        ),
    ),
    edge_security(
        "/etc/systemd/system/homelab-security-guard.service",
        include_bytes!(
            "../../files/edge/etc/systemd/system/homelab-security-guard.service"
        ),
    ),
    edge_security(
        "/etc/systemd/system/homelab-security-guard.timer",
        include_bytes!(
            "../../files/edge/etc/systemd/system/homelab-security-guard.timer"
        ),
    ),
    edge_security(
        "/etc/systemd/system/homelab-security-sync.service",
        include_bytes!(
            "../../files/edge/etc/systemd/system/homelab-security-sync.service"
        ),
    ),
    edge_security(
        "/etc/systemd/system/homelab-security-sync.timer",
        include_bytes!("../../files/edge/etc/systemd/system/homelab-security-sync.timer"),
    ),
    edge_security(
        "/etc/systemd/system/traefik-edge.service.d/security.conf",
        include_bytes!(
            "../../files/edge/etc/systemd/system/traefik-edge.service.d/security.conf"
        ),
    ),
    Entry {
        path: "/etc/homelab-mesh-forward.nft",
        mode: 0o644,
        group: "root",
        hosts: &["sentinel"],
        body: include_bytes!("../../files/all/etc/homelab-mesh-forward.nft"),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/nft", "--check", "-f", "{}"],
        },
    },
    Entry {
        path: "/etc/homelab-monitoring/disk-health.json",
        mode: 0o644,
        group: "root",
        hosts: &["sentinel"],
        body: include_bytes!(
            "../../files/sentinel/etc/homelab-monitoring/disk-health.json"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab-monitoring/disk-health.json",
        mode: 0o644,
        group: "root",
        hosts: &["pve"],
        body: include_bytes!("../../files/pve/etc/homelab-monitoring/disk-health.json"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab-native-resources.json",
        mode: 0o644,
        group: "root",
        hosts: &["db", "nas", "nextcloud", "pve", "sentinel"],
        body: include_bytes!("../../files/all/etc/homelab-native-resources.json"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab-pgadmin/backend.nft",
        mode: 0o644,
        group: "root",
        hosts: &["db"],
        body: include_bytes!("../../files/all/etc/homelab-pgadmin/backend.nft"),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/nft", "--check", "-f", "{}"],
        },
    },
    Entry {
        path: "/etc/homelab-secrets/manifest.json",
        mode: 0o644,
        group: "root",
        hosts: &["db"],
        body: include_bytes!("../../files/db/etc/homelab-secrets/manifest.json"),
        // The runtime runs again, so /run/homelab-secrets follows the manifest.
        rollout: Rollout::Checked {
            check: &[],
            unit: "homelab-secrets.service",
        },
    },
    Entry {
        path: "/etc/homelab-secrets/manifest.json",
        mode: 0o644,
        group: "root",
        hosts: &["monitor"],
        body: include_bytes!("../../files/monitor/etc/homelab-secrets/manifest.json"),
        // The runtime runs again, so /run/homelab-secrets follows the manifest.
        rollout: Rollout::Checked {
            check: &[],
            unit: "homelab-secrets.service",
        },
    },
    Entry {
        path: "/etc/homelab-secrets/manifest.json",
        mode: 0o644,
        group: "root",
        hosts: &["pve"],
        body: include_bytes!("../../files/pve/etc/homelab-secrets/manifest.json"),
        // The runtime runs again, so /run/homelab-secrets follows the manifest.
        rollout: Rollout::Checked {
            check: &[],
            unit: "homelab-secrets.service",
        },
    },
    Entry {
        path: "/etc/homelab-secrets/manifest.json",
        mode: 0o644,
        group: "root",
        hosts: &["adguard"],
        body: include_bytes!("../../files/adguard/etc/homelab-secrets/manifest.json"),
        // The runtime runs again, so /run/homelab-secrets follows the manifest.
        rollout: Rollout::Checked {
            check: &[],
            unit: "homelab-secrets.service",
        },
    },
    Entry {
        path: "/etc/homelab-secrets/manifest.json",
        mode: 0o644,
        group: "root",
        hosts: &["pbs"],
        body: include_bytes!("../../files/pbs/etc/homelab-secrets/manifest.json"),
        // The runtime runs again, so /run/homelab-secrets follows the manifest.
        rollout: Rollout::Checked {
            check: &[],
            unit: "homelab-secrets.service",
        },
    },
    Entry {
        path: "/etc/homelab-secrets/manifest.json",
        mode: 0o644,
        group: "root",
        hosts: &["nas"],
        body: include_bytes!("../../files/nas/etc/homelab-secrets/manifest.json"),
        // The runtime runs again, so /run/homelab-secrets follows the manifest.
        rollout: Rollout::Checked {
            check: &[],
            unit: "homelab-secrets.service",
        },
    },
    Entry {
        path: "/etc/homelab-secrets/manifest.json",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!("../../files/edge/etc/homelab-secrets/manifest.json"),
        // The runtime runs again, so /run/homelab-secrets follows the manifest.
        rollout: Rollout::Checked {
            check: &[],
            unit: "homelab-secrets.service",
        },
    },
    Entry {
        path: "/etc/homelab-secrets/manifest.json",
        mode: 0o644,
        group: "root",
        hosts: &["mesh"],
        body: include_bytes!("../../files/mesh/etc/homelab-secrets/manifest.json"),
        // The runtime runs again, so /run/homelab-secrets follows the manifest.
        rollout: Rollout::Checked {
            check: &[],
            unit: "homelab-secrets.service",
        },
    },
    Entry {
        path: "/etc/homelab-secrets/manifest.json",
        mode: 0o644,
        group: "root",
        hosts: &["nextcloud"],
        body: include_bytes!("../../files/nextcloud/etc/homelab-secrets/manifest.json"),
        // The runtime runs again, so /run/homelab-secrets follows the manifest.
        rollout: Rollout::Checked {
            check: &[],
            unit: "homelab-secrets.service",
        },
    },
    Entry {
        path: "/etc/homelab-secrets/manifest.json",
        mode: 0o644,
        group: "root",
        hosts: &["sentinel"],
        body: include_bytes!("../../files/sentinel/etc/homelab-secrets/manifest.json"),
        // The runtime runs again, so /run/homelab-secrets follows the manifest.
        rollout: Rollout::Checked {
            check: &[],
            unit: "homelab-secrets.service",
        },
    },
    Entry {
        path: "/etc/homelab-secrets/manifest.json",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!("../../files/main/etc/homelab-secrets/manifest.json"),
        // The runtime runs again, so /run/homelab-secrets follows the manifest.
        rollout: Rollout::Checked {
            check: &[],
            unit: "homelab-secrets.service",
        },
    },
    Entry {
        path: "/etc/homelab-services/main-backends.nft",
        mode: 0o600,
        group: "root",
        hosts: &["main"],
        body: include_bytes!("../../files/all/etc/homelab-services/main-backends.nft"),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/nft", "--check", "-f", "{}"],
        },
    },
    Entry {
        path: "/etc/homelab/app-health.json",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!("../../files/edge/etc/homelab/app-health.json"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab/app-health.json",
        mode: 0o644,
        group: "root",
        hosts: &["db"],
        body: include_bytes!("../../files/db/etc/homelab/app-health.json"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab/app-health.json",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!("../../files/main/etc/homelab/app-health.json"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/keepalived/keepalived.conf",
        mode: 0o644,
        group: "root",
        hosts: &["sentinel"],
        body: include_bytes!("../../files/sentinel/etc/keepalived/keepalived.conf"),
        rollout: Rollout::Checked {
            check: &["/usr/sbin/keepalived", "--config-test", "--use-file", "{}"],
            unit: "keepalived.service",
        },
    },
    Entry {
        path: "/etc/keepalived/keepalived.conf",
        mode: 0o644,
        group: "root",
        hosts: &["adguard"],
        body: include_bytes!("../../files/adguard/etc/keepalived/keepalived.conf"),
        rollout: Rollout::Checked {
            check: &["/usr/sbin/keepalived", "--config-test", "--use-file", "{}"],
            unit: "keepalived.service",
        },
    },
    Entry {
        path: "/etc/loki/config.yaml",
        mode: 0o640,
        group: "loki",
        hosts: &["monitor"],
        body: include_bytes!("../../files/all/etc/loki/config.yaml"),
        rollout: Rollout::Checked {
            check: &[
                "/usr/local/libexec/homelab-logging/loki",
                "-config.file={}",
                "-verify-config",
            ],
            unit: "loki.service",
        },
    },
    Entry {
        path: "/etc/nftables.d/homelab-storage.nft",
        mode: 0o644,
        group: "root",
        hosts: &["nas"],
        body: include_bytes!("../../files/nas/etc/nftables.d/homelab-storage.nft"),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/nft", "--check", "-f", "{}"],
        },
    },
    Entry {
        path: "/etc/nftables.d/homelab-storage.nft",
        mode: 0o644,
        group: "root",
        hosts: &["nextcloud"],
        body: include_bytes!("../../files/nextcloud/etc/nftables.d/homelab-storage.nft"),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/nft", "--check", "-f", "{}"],
        },
    },
    Entry {
        path: "/etc/nftables.d/meshnet-dns.nft",
        mode: 0o644,
        group: "root",
        hosts: &["mesh"],
        body: include_bytes!("../../files/mesh/etc/nftables.d/meshnet-dns.nft"),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/nft", "--check", "-f", "{}"],
        },
    },
    Entry {
        path: "/etc/nftables.d/meshnet-dns.nft",
        mode: 0o644,
        group: "root",
        hosts: &["sentinel"],
        body: include_bytes!("../../files/sentinel/etc/nftables.d/meshnet-dns.nft"),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/nft", "--check", "-f", "{}"],
        },
    },
    Entry {
        path: "/etc/nginx/conf.d/mira-agentmail.conf",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!("../../files/all/etc/nginx/conf.d/mira-agentmail.conf"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: COMPUTER_PEERS,
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!("../../files/all/etc/nginx/conf.d/mira-computer.conf"),
        rollout: COMPUTER_PROXY,
    },
    Entry {
        path: COMPUTER_SITE,
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/main/etc/nginx/sites-available/mira-computer-https"
        ),
        rollout: COMPUTER_PROXY,
    },
    Entry {
        path: "/etc/apt/apt.conf.d/52homelab-package-lists",
        mode: 0o644,
        group: "root",
        hosts: &[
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
        ],
        body: include_bytes!(
            "../../files/all/etc/apt/apt.conf.d/52homelab-package-lists"
        ),
        rollout: Rollout::Plain,
    },
    // Auth keeps running while Docker restarts, as the containers on Main do.
    Entry {
        path: "/etc/docker/daemon.json",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!("../../files/edge/etc/docker/daemon.json"),
        rollout: Rollout::Checked {
            check: &["/usr/bin/dockerd", "--validate", "--config-file", "{}"],
            unit: "docker.service",
        },
    },
    apt_network("/etc/systemd/system/apt-daily.service.d/40-homelab-network.conf"),
    apt_network(
        "/etc/systemd/system/apt-daily-upgrade.service.d/40-homelab-network.conf",
    ),
    Entry {
        path: "/etc/systemd/system/apt-daily.timer.d/20-homelab-refresh.conf",
        mode: 0o644,
        group: "root",
        hosts: &[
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
        ],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/apt-daily.timer.d/20-homelab-refresh.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/apt/preferences.d/homelab-nut-local",
        mode: 0o644,
        group: "root",
        hosts: &["pve", "sentinel"],
        body: include_bytes!("../../files/all/etc/apt/preferences.d/homelab-nut-local"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/apt/preferences.d/homelab-pgdg-client",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/main/etc/apt/preferences.d/homelab-pgdg-client"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/apt/preferences.d/pbs-client",
        mode: 0o644,
        group: "root",
        hosts: &["sentinel"],
        body: include_bytes!("../../files/sentinel/etc/apt/preferences.d/pbs-client"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/nut/local-build/README.md",
        mode: 0o644,
        group: "root",
        hosts: &["sentinel"],
        body: include_bytes!("../../files/all/etc/nut/local-build/README.md"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/nut/local-build/apc-bxmi-shutdown-return-2.8.5.patch",
        mode: 0o644,
        group: "root",
        hosts: &["sentinel"],
        body: include_bytes!(
            "../../files/all/etc/nut/local-build/apc-bxmi-shutdown-return-2.8.5.patch"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/nut-monitor.service.d/20-pve-guests.conf",
        mode: 0o644,
        group: "root",
        hosts: &["pve"],
        body: include_bytes!(
            "../../files/pve/etc/systemd/system/nut-monitor.service.d/20-pve-guests.conf"
        ),
        rollout: Rollout::Guarded { check: &[] },
    },
    Entry {
        path: "/etc/nut/local-shutdown.conf",
        mode: 0o644,
        group: "root",
        hosts: &["sentinel"],
        body: include_bytes!("../../files/all/etc/nut/local-shutdown.conf"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/nut/nut.conf",
        mode: 0o640,
        group: "nut",
        hosts: &["sentinel"],
        body: include_bytes!("../../files/sentinel/etc/nut/nut.conf"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/nut/nut.conf",
        mode: 0o640,
        group: "nut",
        hosts: &["pve"],
        body: include_bytes!("../../files/pve/etc/nut/nut.conf"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/nut/ups.conf",
        mode: 0o640,
        group: "nut",
        hosts: &["sentinel"],
        body: include_bytes!("../../files/sentinel/etc/nut/ups.conf"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/nut/upsd.conf",
        mode: 0o640,
        group: "nut",
        hosts: &["sentinel"],
        body: include_bytes!("../../files/sentinel/etc/nut/upsd.conf"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/nut/upssched.conf",
        mode: 0o640,
        group: "nut",
        hosts: &["sentinel"],
        body: include_bytes!("../../files/sentinel/etc/nut/upssched.conf"),
        rollout: Rollout::Plain,
    },
    Entry {
        // The certificate distributor on Edge. sshd reads this file as the account, next to
        // the account's own `authorized_keys`, which stays outside the host files.
        path: "/etc/ssh/homelab-authorized-keys.rajohan",
        mode: 0o644,
        group: "root",
        hosts: &["adguard", "db", "main", "monitor", "pbs", "pve", "sentinel"],
        body: include_bytes!("../../files/all/etc/ssh/homelab-authorized-keys.rajohan"),
        rollout: Rollout::Guarded {
            check: &["/usr/bin/ssh-keygen", "-l", "-f", "{}"],
        },
    },
    Entry {
        path: "/etc/ssh/sshd_config.d/00-homelab-key-only.conf",
        mode: 0o644,
        group: "root",
        hosts: &["adguard", "pbs", "pve", "sentinel"],
        body: include_bytes!(
            "../../files/all/etc/ssh/sshd_config.d/00-homelab-key-only.conf"
        ),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/sshd", "-t", "-f", "{}"],
        },
    },
    Entry {
        path: "/etc/ssh/sshd_config.d/00-homelab.conf",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!("../../files/all/etc/ssh/sshd_config.d/00-homelab.conf"),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/sshd", "-t", "-f", "{}"],
        },
    },
    Entry {
        path: "/etc/ssh/sshd_config.d/00-monitor-key-only.conf",
        mode: 0o644,
        group: "root",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/ssh/sshd_config.d/00-monitor-key-only.conf"
        ),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/sshd", "-t", "-f", "{}"],
        },
    },
    Entry {
        path: "/etc/ssh/sshd_config.d/10-homelab-key-only.conf",
        mode: 0o644,
        group: "root",
        hosts: &["db", "edge", "nas", "nextcloud"],
        body: include_bytes!(
            "../../files/all/etc/ssh/sshd_config.d/10-homelab-key-only.conf"
        ),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/sshd", "-t", "-f", "{}"],
        },
    },
    Entry {
        path: "/etc/sudoers.d/10-homelab-rajohan",
        mode: 0o440,
        group: "root",
        hosts: &["db", "edge", "nas", "nextcloud"],
        body: include_bytes!("../../files/all/etc/sudoers.d/10-homelab-rajohan"),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/visudo", "-cf", "{}"],
        },
    },
    Entry {
        path: "/etc/sudoers.d/99-rajohan-admin",
        mode: 0o440,
        group: "root",
        hosts: &["main"],
        body: include_bytes!("../../files/main/etc/sudoers.d/99-rajohan-admin"),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/visudo", "-cf", "{}"],
        },
    },
    Entry {
        path: "/etc/sudoers.d/99-rajohan-admin",
        mode: 0o440,
        group: "root",
        hosts: &["adguard", "mesh", "pbs", "pve", "sentinel"],
        body: include_bytes!(
            "../../files/adguard+mesh+pbs+pve+sentinel/etc/sudoers.d/99-rajohan-admin"
        ),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/visudo", "-cf", "{}"],
        },
    },
    Entry {
        path: "/etc/sudoers.d/homelab-backup-control",
        mode: 0o440,
        group: "root",
        hosts: &["pbs", "pve", "sentinel"],
        body: include_bytes!(
            "../../files/pbs+pve+sentinel/etc/sudoers.d/homelab-backup-control"
        ),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/visudo", "-cf", "{}"],
        },
    },
    Entry {
        path: "/etc/sudoers.d/homelab-updater",
        mode: 0o440,
        group: "root",
        hosts: &[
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
        ],
        body: include_bytes!("../../files/all/etc/sudoers.d/homelab-updater"),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/visudo", "-cf", "{}"],
        },
    },
    Entry {
        path: "/etc/sudoers.d/homelab-updater-rust",
        mode: 0o440,
        group: "root",
        hosts: &["main"],
        body: include_bytes!("../../files/main/etc/sudoers.d/homelab-updater-rust"),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/visudo", "-cf", "{}"],
        },
    },
    Entry {
        path: "/etc/sudoers.d/homelab-updater-rust",
        mode: 0o440,
        group: "root",
        hosts: &["pve"],
        body: include_bytes!("../../files/pve/etc/sudoers.d/homelab-updater-rust"),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/visudo", "-cf", "{}"],
        },
    },
    Entry {
        path: "/etc/sudoers.d/homelab-updater-rust",
        mode: 0o440,
        group: "root",
        hosts: &[
            "adguard",
            "db",
            "mesh",
            "monitor",
            "nas",
            "nextcloud",
            "pbs",
            "sentinel",
        ],
        body: include_bytes!(
            "../../files/adguard+db+mesh+monitor+nas+nextcloud+pbs+sentinel/etc/sudoers.d/homelab-updater-rust"
        ),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/visudo", "-cf", "{}"],
        },
    },
    Entry {
        path: "/etc/sudoers.d/homelab-updater-rust",
        mode: 0o440,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!("../../files/edge/etc/sudoers.d/homelab-updater-rust"),
        rollout: Rollout::Guarded {
            check: &["/usr/sbin/visudo", "-cf", "{}"],
        },
    },
    Entry {
        path: "/etc/victoriametrics/rules/app-rules.yml",
        mode: 0o644,
        group: "vmalert",
        hosts: &["monitor"],
        body: include_bytes!("../../files/all/etc/victoriametrics/rules/app-rules.yml"),
        rollout: Rollout::Checked {
            check: &["/usr/local/bin/vmalert", "-rule={}", "-dryRun"],
            unit: "vmalert.service",
        },
    },
    Entry {
        path: "/etc/victoriametrics/rules/edge-security-rules.yml",
        mode: 0o640,
        group: "vmalert",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/victoriametrics/rules/edge-security-rules.yml"
        ),
        rollout: Rollout::Checked {
            check: &["/usr/local/bin/vmalert", "-rule={}", "-dryRun"],
            unit: "vmalert.service",
        },
    },
    Entry {
        path: "/etc/victoriametrics/rules/certificate-rules.yml",
        mode: 0o640,
        group: "vmalert",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/victoriametrics/rules/certificate-rules.yml"
        ),
        rollout: Rollout::Checked {
            check: &["/usr/local/bin/vmalert", "-rule={}", "-dryRun"],
            unit: "vmalert.service",
        },
    },
    Entry {
        path: "/etc/victoriametrics/rules/disk-health-rules.yml",
        mode: 0o640,
        group: "vmalert",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/victoriametrics/rules/disk-health-rules.yml"
        ),
        rollout: Rollout::Checked {
            check: &["/usr/local/bin/vmalert", "-rule={}", "-dryRun"],
            unit: "vmalert.service",
        },
    },
    Entry {
        path: "/etc/victoriametrics/rules/extra-rules.yml",
        mode: 0o640,
        group: "vmalert",
        hosts: &["monitor"],
        body: include_bytes!("../../files/all/etc/victoriametrics/rules/extra-rules.yml"),
        rollout: Rollout::Checked {
            check: &["/usr/local/bin/vmalert", "-rule={}", "-dryRun"],
            unit: "vmalert.service",
        },
    },
    Entry {
        path: "/etc/victoriametrics/rules/homelab-docker-access.yml",
        mode: 0o644,
        group: "root",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/victoriametrics/rules/homelab-docker-access.yml"
        ),
        rollout: Rollout::Checked {
            check: &["/usr/local/bin/vmalert", "-rule={}", "-dryRun"],
            unit: "vmalert.service",
        },
    },
    Entry {
        path: "/etc/victoriametrics/rules/homelab-services-network-guard-rules.yml",
        mode: 0o644,
        group: "vmalert",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/victoriametrics/rules/homelab-services-network-guard-rules.yml"
        ),
        rollout: Rollout::Checked {
            check: &["/usr/local/bin/vmalert", "-rule={}", "-dryRun"],
            unit: "vmalert.service",
        },
    },
    Entry {
        path: "/etc/victoriametrics/rules/homelab-worker.yml",
        mode: 0o644,
        group: "vmalert",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/victoriametrics/rules/homelab-worker.yml"
        ),
        rollout: Rollout::Checked {
            check: &["/usr/local/bin/vmalert", "-rule={}", "-dryRun"],
            unit: "vmalert.service",
        },
    },
    Entry {
        path: "/etc/victoriametrics/rules/logging-rules.yml",
        mode: 0o640,
        group: "vmalert",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/victoriametrics/rules/logging-rules.yml"
        ),
        rollout: Rollout::Checked {
            check: &["/usr/local/bin/vmalert", "-rule={}", "-dryRun"],
            unit: "vmalert.service",
        },
    },
    Entry {
        path: "/etc/victoriametrics/rules/meshnet-rules.yml",
        mode: 0o640,
        group: "vmalert",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/victoriametrics/rules/meshnet-rules.yml"
        ),
        rollout: Rollout::Checked {
            check: &["/usr/local/bin/vmalert", "-rule={}", "-dryRun"],
            unit: "vmalert.service",
        },
    },
    Entry {
        path: "/etc/victoriametrics/rules/proxmox-auth-rules.yml",
        mode: 0o644,
        group: "vmalert",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/victoriametrics/rules/proxmox-auth-rules.yml"
        ),
        rollout: Rollout::Checked {
            check: &["/usr/local/bin/vmalert", "-rule={}", "-dryRun"],
            unit: "vmalert.service",
        },
    },
    Entry {
        path: "/etc/victoriametrics/rules/rules.yml",
        mode: 0o640,
        group: "vmalert",
        hosts: &["monitor"],
        body: include_bytes!("../../files/all/etc/victoriametrics/rules/rules.yml"),
        rollout: Rollout::Checked {
            check: &["/usr/local/bin/vmalert", "-rule={}", "-dryRun"],
            unit: "vmalert.service",
        },
    },
    Entry {
        path: "/etc/victoriametrics/rules/secrets-rules.yml",
        mode: 0o644,
        group: "vmalert",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/victoriametrics/rules/secrets-rules.yml"
        ),
        rollout: Rollout::Checked {
            check: &["/usr/local/bin/vmalert", "-rule={}", "-dryRun"],
            unit: "vmalert.service",
        },
    },
    Entry {
        path: "/etc/victoriametrics/rules/sentinel-watch-rules.yml",
        mode: 0o640,
        group: "vmalert",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/victoriametrics/rules/sentinel-watch-rules.yml"
        ),
        rollout: Rollout::Checked {
            check: &["/usr/local/bin/vmalert", "-rule={}", "-dryRun"],
            unit: "vmalert.service",
        },
    },
    Entry {
        path: "/etc/victoriametrics/rules/storage-rules.yml",
        mode: 0o640,
        group: "vmalert",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/victoriametrics/rules/storage-rules.yml"
        ),
        rollout: Rollout::Checked {
            check: &["/usr/local/bin/vmalert", "-rule={}", "-dryRun"],
            unit: "vmalert.service",
        },
    },
    Entry {
        path: "/etc/victoriametrics/rules/watchdog-rules.yml",
        mode: 0o640,
        group: "vmalert",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/victoriametrics/rules/watchdog-rules.yml"
        ),
        rollout: Rollout::Checked {
            check: &["/usr/local/bin/vmalert", "-rule={}", "-dryRun"],
            unit: "vmalert.service",
        },
    },
    Entry {
        path: "/etc/victoriametrics/scrape.yml",
        mode: 0o640,
        group: "victoriametrics",
        hosts: &["monitor"],
        body: include_bytes!("../../files/all/etc/victoriametrics/scrape.yml"),
        rollout: Rollout::Checked {
            check: &[
                "/usr/local/bin/victoria-metrics",
                "-promscrape.config={}",
                "-promscrape.config.dryRun",
            ],
            unit: "victoriametrics.service",
        },
    },
    Entry {
        path: "/etc/vzdump.conf",
        mode: 0o644,
        group: "root",
        hosts: &["pve"],
        body: include_bytes!("../../files/all/etc/vzdump.conf"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/NetworkManager.service.d/homelab-guard.conf",
        mode: 0o644,
        group: "root",
        hosts: &["sentinel"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/NetworkManager.service.d/homelab-guard.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/adguardhome-sync.service",
        mode: 0o644,
        group: "root",
        hosts: &["adguard"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/adguardhome-sync.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/alertmanager.service",
        mode: 0o644,
        group: "root",
        hosts: &["monitor"],
        body: include_bytes!("../../files/all/etc/systemd/system/alertmanager.service"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/blackbox-exporter.service",
        mode: 0o644,
        group: "root",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/blackbox-exporter.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/code-server.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!("../../files/all/etc/systemd/system/code-server.service"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/code-server.service.d/50-github-secrets.conf",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/code-server.service.d/50-github-secrets.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/containerd.service.d/30-homelab-storage.conf",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/containerd.service.d/30-homelab-storage.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/docker.service.d/20-homelab-services-backends.conf",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/docker.service.d/20-homelab-services-backends.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/docker.service.d/30-homelab-storage.conf",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/docker.service.d/30-homelab-storage.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/docker.service.d/40-network-ready.conf",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/docker.service.d/40-network-ready.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/docker.service.d/jackett-logging.conf",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/docker.service.d/jackett-logging.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/logrotate.d/homelab-traefik-edge",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!("../../files/edge/etc/logrotate.d/homelab-traefik-edge"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/logrotate.timer.d/30-homelab-size-check.conf",
        mode: 0o644,
        group: "root",
        hosts: &["edge", "main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/logrotate.timer.d/30-homelab-size-check.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/meshnet-dns.service",
        mode: 0o644,
        group: "root",
        hosts: &["mesh", "sentinel"],
        body: include_bytes!("../../files/all/etc/systemd/system/meshnet-dns.service"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/nextcloud-cron.service",
        mode: 0o644,
        group: "root",
        hosts: &["nextcloud"],
        body: include_bytes!("../../files/all/etc/systemd/system/nextcloud-cron.service"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-nextcloud-apps.service",
        mode: 0o644,
        group: "root",
        hosts: &["nextcloud"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-nextcloud-apps.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/homelab-nextcloud-apps.timer",
        mode: 0o644,
        group: "root",
        hosts: &["nextcloud"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-nextcloud-apps.timer"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/nextcloud-cron.timer",
        mode: 0o644,
        group: "root",
        hosts: &["nextcloud"],
        body: include_bytes!("../../files/all/etc/systemd/system/nextcloud-cron.timer"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/nextcloud-shared-scan.service",
        mode: 0o644,
        group: "root",
        hosts: &["nextcloud"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/nextcloud-shared-scan.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/nextcloud-shared-scan.timer",
        mode: 0o644,
        group: "root",
        hosts: &["nextcloud"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/nextcloud-shared-scan.timer"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/node-exporter.service",
        mode: 0o644,
        group: "root",
        hosts: &["db", "edge"],
        body: include_bytes!(
            "../../files/db+edge/etc/systemd/system/node-exporter.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/node-exporter.service",
        mode: 0o644,
        group: "root",
        hosts: &[
            "adguard",
            "main",
            "mesh",
            "monitor",
            "nas",
            "nextcloud",
            "pbs",
            "pve",
            "sentinel",
        ],
        body: include_bytes!(
            "../../files/adguard+main+mesh+monitor+nas+nextcloud+pbs+pve+sentinel/etc/systemd/system/node-exporter.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/nordvpnd-killswitch.service.d/10-early-boot.conf",
        mode: 0o644,
        group: "root",
        hosts: &["mesh"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/nordvpnd-killswitch.service.d/10-early-boot.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/nut-server.service.d/network.conf",
        mode: 0o644,
        group: "root",
        hosts: &["sentinel"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/nut-server.service.d/network.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/php8.4-fpm.service.d/valkey.conf",
        mode: 0o644,
        group: "root",
        hosts: &["nextcloud"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/php8.4-fpm.service.d/valkey.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/sentinel-backup.service",
        mode: 0o644,
        group: "root",
        hosts: &["sentinel"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/sentinel-backup.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/sentinel-backup.timer",
        mode: 0o644,
        group: "root",
        hosts: &["sentinel"],
        body: include_bytes!("../../files/all/etc/systemd/system/sentinel-backup.timer"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/smbd.service.d/storage.conf",
        mode: 0o644,
        group: "root",
        hosts: &["nas"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/smbd.service.d/storage.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/victoriametrics.service",
        mode: 0o644,
        group: "root",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/victoriametrics.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/vmalert.service",
        mode: 0o644,
        group: "root",
        hosts: &["monitor"],
        body: include_bytes!("../../files/all/etc/systemd/system/vmalert.service"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/var/lib/homelab-updater/.ssh/authorized_keys",
        mode: 0o644,
        group: "root",
        hosts: &["adguard"],
        body: include_bytes!(
            "../../files/adguard/var/lib/homelab-updater/.ssh/authorized_keys"
        ),
        rollout: Rollout::Guarded {
            check: &["/usr/bin/ssh-keygen", "-l", "-f", "{}"],
        },
    },
    Entry {
        path: "/var/lib/homelab-updater/.ssh/authorized_keys",
        mode: 0o644,
        group: "root",
        hosts: &["db"],
        body: include_bytes!(
            "../../files/db/var/lib/homelab-updater/.ssh/authorized_keys"
        ),
        rollout: Rollout::Guarded {
            check: &["/usr/bin/ssh-keygen", "-l", "-f", "{}"],
        },
    },
    Entry {
        path: "/var/lib/homelab-updater/.ssh/authorized_keys",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/edge/var/lib/homelab-updater/.ssh/authorized_keys"
        ),
        rollout: Rollout::Guarded {
            check: &["/usr/bin/ssh-keygen", "-l", "-f", "{}"],
        },
    },
    Entry {
        path: "/var/lib/homelab-updater/.ssh/authorized_keys",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/main/var/lib/homelab-updater/.ssh/authorized_keys"
        ),
        rollout: Rollout::Guarded {
            check: &["/usr/bin/ssh-keygen", "-l", "-f", "{}"],
        },
    },
    Entry {
        path: "/var/lib/homelab-updater/.ssh/authorized_keys",
        mode: 0o644,
        group: "root",
        hosts: &["mesh"],
        body: include_bytes!(
            "../../files/mesh/var/lib/homelab-updater/.ssh/authorized_keys"
        ),
        rollout: Rollout::Guarded {
            check: &["/usr/bin/ssh-keygen", "-l", "-f", "{}"],
        },
    },
    Entry {
        path: "/var/lib/homelab-updater/.ssh/authorized_keys",
        mode: 0o644,
        group: "root",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/monitor/var/lib/homelab-updater/.ssh/authorized_keys"
        ),
        rollout: Rollout::Guarded {
            check: &["/usr/bin/ssh-keygen", "-l", "-f", "{}"],
        },
    },
    Entry {
        path: "/var/lib/homelab-updater/.ssh/authorized_keys",
        mode: 0o644,
        group: "root",
        hosts: &["nas"],
        body: include_bytes!(
            "../../files/nas/var/lib/homelab-updater/.ssh/authorized_keys"
        ),
        rollout: Rollout::Guarded {
            check: &["/usr/bin/ssh-keygen", "-l", "-f", "{}"],
        },
    },
    Entry {
        path: "/var/lib/homelab-updater/.ssh/authorized_keys",
        mode: 0o644,
        group: "root",
        hosts: &["nextcloud"],
        body: include_bytes!(
            "../../files/nextcloud/var/lib/homelab-updater/.ssh/authorized_keys"
        ),
        rollout: Rollout::Guarded {
            check: &["/usr/bin/ssh-keygen", "-l", "-f", "{}"],
        },
    },
    Entry {
        path: "/var/lib/homelab-updater/.ssh/authorized_keys",
        mode: 0o644,
        group: "root",
        hosts: &["pbs"],
        body: include_bytes!(
            "../../files/pbs/var/lib/homelab-updater/.ssh/authorized_keys"
        ),
        rollout: Rollout::Guarded {
            check: &["/usr/bin/ssh-keygen", "-l", "-f", "{}"],
        },
    },
    Entry {
        path: "/var/lib/homelab-updater/.ssh/authorized_keys",
        mode: 0o644,
        group: "root",
        hosts: &["pve"],
        body: include_bytes!(
            "../../files/pve/var/lib/homelab-updater/.ssh/authorized_keys"
        ),
        rollout: Rollout::Guarded {
            check: &["/usr/bin/ssh-keygen", "-l", "-f", "{}"],
        },
    },
    Entry {
        path: "/var/lib/homelab-updater/.ssh/authorized_keys",
        mode: 0o644,
        group: "root",
        hosts: &["sentinel"],
        body: include_bytes!(
            "../../files/sentinel/var/lib/homelab-updater/.ssh/authorized_keys"
        ),
        rollout: Rollout::Guarded {
            check: &["/usr/bin/ssh-keygen", "-l", "-f", "{}"],
        },
    },
    Entry {
        path: "/var/lib/pbs-recovery/.ssh/authorized_keys",
        mode: 0o640,
        group: "pbs-recovery",
        hosts: &["sentinel"],
        body: include_bytes!("../../files/all/var/lib/pbs-recovery/.ssh/authorized_keys"),
        rollout: Rollout::Guarded {
            check: &["/usr/bin/ssh-keygen", "-l", "-f", "{}"],
        },
    },
    Entry {
        path: "/var/lib/pve-recovery/.ssh/authorized_keys",
        mode: 0o640,
        group: "pve-recovery",
        hosts: &["sentinel"],
        body: include_bytes!("../../files/all/var/lib/pve-recovery/.ssh/authorized_keys"),
        rollout: Rollout::Guarded {
            check: &["/usr/bin/ssh-keygen", "-l", "-f", "{}"],
        },
    },
];

// Files a release no longer uses: drop-ins folded into their unit and scripts the host tool
// replaced. An entry stays until every host it names has run `--apply` with it; the ones
// up to 1.5.0 are gone from all of them.
pub(super) const RETIRED: &[(&str, &[&str])] = &[
    // The interim route for StremThru; `private-apps.yml` carries it now.
    ("/etc/homelab-edge/dynamic/stremthru-proxy.yml", &["edge"]),
    // `homelab-host stack dashboard compose` delivers the worker's identities.
    ("/etc/homelab-dashboard/compose.py", &["main"]),
    // Retired Node.js editor import scripts.
    (
        "/usr/local/lib/code-server-gist-bridge/gist-bridge/bridge.cjs",
        &["main"],
    ),
    (
        "/usr/local/lib/code-server-gist-bridge/portable-plan.cjs",
        &["main"],
    ),
    (
        "/usr/local/lib/code-server-gist-bridge/portable-source.cjs",
        &["main"],
    ),
    // `homelab-host secrets pgadmin` writes pgAdmin's password file.
    ("/usr/local/lib/homelab-pgadmin/doppler_reader.py", &["db"]),
    // Set up by hand before the host files existed. It sorts after
    // `52homelab-package-lists` and put the daily refresh of the package lists back.
    (
        "/etc/apt/apt.conf.d/90homelab-update-observation",
        &[
            "adguard",
            "db",
            "edge",
            "mesh",
            "monitor",
            "nas",
            "nextcloud",
            "pbs",
            "pve",
            "sentinel",
        ],
    ),
];
