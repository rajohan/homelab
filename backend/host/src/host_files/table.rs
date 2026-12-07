// Generated from backend/host/files. One row per file and per set of hosts that share its content.
use super::Entry;

pub(super) const FILES: &[Entry] = &[
    Entry {
        path: "/etc/homelab-monitoring/monitor-access.nft",
        mode: 0o644,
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
    },
    Entry {
        path: "/etc/homelab-monitoring/monitor-access.nft",
        mode: 0o644,
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/monitor/etc/homelab-monitoring/monitor-access.nft"
        ),
    },
    Entry {
        path: "/etc/homelab-monitoring/monitor-access.nft",
        mode: 0o644,
        hosts: &["pve"],
        body: include_bytes!("../../files/pve/etc/homelab-monitoring/monitor-access.nft"),
    },
    Entry {
        path: "/etc/systemd/system/AdGuardHome.service.d/web-access.conf",
        mode: 0o644,
        hosts: &["adguard", "sentinel"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/AdGuardHome.service.d/web-access.conf"
        ),
    },
    Entry {
        path: "/etc/systemd/system/adguard-web-access.service",
        mode: 0o644,
        hosts: &["adguard", "sentinel"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/adguard-web-access.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/alloy.service",
        mode: 0o644,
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
    },
    Entry {
        path: "/etc/systemd/system/alloy.service.d/homelab-secrets.conf",
        mode: 0o644,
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
            "../../files/all/etc/systemd/system/alloy.service.d/homelab-secrets.conf"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-host-files.service",
        mode: 0o644,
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
    },
    Entry {
        path: "/etc/systemd/system/homelab-host-files.timer",
        mode: 0o644,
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
    },
    Entry {
        path: "/etc/systemd/system/homelab-https.socket",
        mode: 0o644,
        hosts: &["pve"],
        body: include_bytes!("../../files/pve/etc/systemd/system/homelab-https.socket"),
    },
    Entry {
        path: "/etc/systemd/system/homelab-https.socket",
        mode: 0o644,
        hosts: &["pbs"],
        body: include_bytes!("../../files/pbs/etc/systemd/system/homelab-https.socket"),
    },
    Entry {
        path: "/etc/systemd/system/loki.service",
        mode: 0o644,
        hosts: &["monitor"],
        body: include_bytes!("../../files/all/etc/systemd/system/loki.service"),
    },
    Entry {
        path: "/etc/systemd/system/pve-exporter.service",
        mode: 0o644,
        hosts: &["monitor"],
        body: include_bytes!("../../files/all/etc/systemd/system/pve-exporter.service"),
    },
    Entry {
        path: "/etc/systemd/system/pve-exporter.service.d/homelab-secrets.conf",
        mode: 0o644,
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/pve-exporter.service.d/homelab-secrets.conf"
        ),
    },
    Entry {
        path: "/etc/systemd/system/smartctl-exporter.service",
        mode: 0o644,
        hosts: &["pve"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/smartctl-exporter.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/traefik-edge.service",
        mode: 0o644,
        hosts: &["edge"],
        body: include_bytes!("../../files/all/etc/systemd/system/traefik-edge.service"),
    },
    Entry {
        path: "/etc/systemd/system/traefik-edge.service.d/homelab-secrets.conf",
        mode: 0o644,
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/traefik-edge.service.d/homelab-secrets.conf"
        ),
    },
    Entry {
        path: "/etc/systemd/system/traefik-edge.service.d/private.conf",
        mode: 0o644,
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/traefik-edge.service.d/private.conf"
        ),
    },
    Entry {
        path: "/etc/systemd/system/code-server-gist-bridge.service",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/code-server-gist-bridge.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/code-server-gist-bridge.timer",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/code-server-gist-bridge.timer"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-app-health.service",
        mode: 0o644,
        hosts: &["edge", "main"],
        body: include_bytes!(
            "../../files/edge+main/etc/systemd/system/homelab-app-health.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-app-health.service",
        mode: 0o644,
        hosts: &["db"],
        body: include_bytes!(
            "../../files/db/etc/systemd/system/homelab-app-health.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-app-health.service",
        mode: 0o644,
        hosts: &["nas", "nextcloud"],
        body: include_bytes!(
            "../../files/nas+nextcloud/etc/systemd/system/homelab-app-health.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-app-health.service.d/docker-access.conf",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-app-health.service.d/docker-access.conf"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-app-health.timer",
        mode: 0o644,
        hosts: &["db", "edge", "main"],
        body: include_bytes!(
            "../../files/db+edge+main/etc/systemd/system/homelab-app-health.timer"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-app-health.timer",
        mode: 0o644,
        hosts: &["nas", "nextcloud"],
        body: include_bytes!(
            "../../files/nas+nextcloud/etc/systemd/system/homelab-app-health.timer"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-auth.service",
        mode: 0o644,
        hosts: &["edge"],
        body: include_bytes!("../../files/all/etc/systemd/system/homelab-auth.service"),
    },
    Entry {
        path: "/etc/systemd/system/homelab-build-cache-cleanup.service",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-build-cache-cleanup.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-build-cache-cleanup.timer",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-build-cache-cleanup.timer"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-certificates.service",
        mode: 0o644,
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-certificates.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-certificates.timer",
        mode: 0o644,
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-certificates.timer"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-container-resources.service",
        mode: 0o644,
        hosts: &["edge", "main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-container-resources.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-container-resources.timer",
        mode: 0o644,
        hosts: &["edge", "main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-container-resources.timer"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-container-routing.service",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/main/etc/systemd/system/homelab-container-routing.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-container-routing.service",
        mode: 0o644,
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/edge/etc/systemd/system/homelab-container-routing.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-dashboard-backend.service",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-dashboard-backend.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-dashboard-worker.service",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-dashboard-worker.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-dashboard-worker.service.d/docker-access.conf",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-dashboard-worker.service.d/docker-access.conf"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-dashboard-worker.service.d/release-secrets.conf",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-dashboard-worker.service.d/release-secrets.conf"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-dashboard.service",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-dashboard.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-dashboard.service.d/backend.conf",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-dashboard.service.d/backend.conf"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-dashboard.service.d/release-secrets.conf",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-dashboard.service.d/release-secrets.conf"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-database-backup-health.service",
        mode: 0o644,
        hosts: &["db"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-database-backup-health.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-database-backup-health.timer",
        mode: 0o644,
        hosts: &["db"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-database-backup-health.timer"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-database-backup.service",
        mode: 0o644,
        hosts: &["db"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-database-backup.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-database-backup.timer",
        mode: 0o644,
        hosts: &["db"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-database-backup.timer"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-docker-access.service",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-docker-access.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-docker-image-cleanup.service",
        mode: 0o644,
        hosts: &["edge", "main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-docker-image-cleanup.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-docker-image-cleanup.timer",
        mode: 0o644,
        hosts: &["edge", "main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-docker-image-cleanup.timer"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-edge-ddns.service",
        mode: 0o644,
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-edge-ddns.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-edge-ddns.service.d/homelab-secrets.conf",
        mode: 0o644,
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-edge-ddns.service.d/homelab-secrets.conf"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-edge-ddns.timer",
        mode: 0o644,
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-edge-ddns.timer"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-edge-private.service",
        mode: 0o644,
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-edge-private.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-https.service",
        mode: 0o644,
        hosts: &["pve"],
        body: include_bytes!("../../files/pve/etc/systemd/system/homelab-https.service"),
    },
    Entry {
        path: "/etc/systemd/system/homelab-https.service",
        mode: 0o644,
        hosts: &["pbs"],
        body: include_bytes!("../../files/pbs/etc/systemd/system/homelab-https.service"),
    },
    Entry {
        path: "/etc/systemd/system/homelab-log-canary.service",
        mode: 0o644,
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
    },
    Entry {
        path: "/etc/systemd/system/homelab-log-canary.timer",
        mode: 0o644,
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
    },
    Entry {
        path: "/etc/systemd/system/homelab-log-delivery.service",
        mode: 0o644,
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-log-delivery.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-log-delivery.timer",
        mode: 0o644,
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-log-delivery.timer"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-mesh-forward.service",
        mode: 0o644,
        hosts: &["sentinel"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-mesh-forward.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-mira-browser-host.service",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-mira-browser-host.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-mira-browser-proxy-a.service",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-mira-browser-proxy-a.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-mira-browser-proxy-b.service",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-mira-browser-proxy-b.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-mira-code-proxy.service",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-mira-code-proxy.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-mira-mail-tunnel.service",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-mira-mail-tunnel.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-mira.service",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!("../../files/all/etc/systemd/system/homelab-mira.service"),
    },
    Entry {
        path: "/etc/systemd/system/homelab-monitor-access.service",
        mode: 0o644,
        hosts: &["db", "edge"],
        body: include_bytes!(
            "../../files/db+edge/etc/systemd/system/homelab-monitor-access.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-monitor-access.service",
        mode: 0o644,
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
    },
    Entry {
        path: "/etc/systemd/system/homelab-native-resources.service",
        mode: 0o644,
        hosts: &["db", "main", "nas", "nextcloud", "pve", "sentinel"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-native-resources.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-native-resources.service.d/health.conf",
        mode: 0o644,
        hosts: &["pve", "sentinel"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-native-resources.service.d/health.conf"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-native-resources.timer",
        mode: 0o644,
        hosts: &["db", "main", "nas", "nextcloud", "pve", "sentinel"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-native-resources.timer"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-pgadmin.service",
        mode: 0o644,
        hosts: &["db"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-pgadmin.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-pgadmin.service.d/homelab-secrets.conf",
        mode: 0o644,
        hosts: &["db"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-pgadmin.service.d/homelab-secrets.conf"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-pgbouncer.service",
        mode: 0o644,
        hosts: &["db"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-pgbouncer.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-secrets.service",
        mode: 0o644,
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
    },
    Entry {
        path: "/etc/systemd/system/homelab-services-backends.service",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-services-backends.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-services-network-guard.service",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-services-network-guard.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-services-network-guard.timer",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-services-network-guard.timer"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-services.service",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-services.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-services.service.d/recovery.conf",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-services.service.d/recovery.conf"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-stack-pins.service",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-stack-pins.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-stack-pins.timer",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-stack-pins.timer"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-storage-firewall.service",
        mode: 0o644,
        hosts: &["nas", "nextcloud"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-storage-firewall.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-terminal-host.service",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-terminal-host.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-tools-backends.service",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-tools-backends.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/homelab-tools.service",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!("../../files/all/etc/systemd/system/homelab-tools.service"),
    },
    Entry {
        path: "/etc/systemd/system/homelab-update-inventory@.service",
        mode: 0o644,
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
    },
    Entry {
        path: "/etc/systemd/system/homelab-update-inventory@.service.d/30-retry.conf",
        mode: 0o644,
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
    },
    Entry {
        path: "/etc/systemd/system/homelab-update-inventory@.timer",
        mode: 0o644,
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
    },
    Entry {
        path: "/etc/systemd/system/homelab-update-inventory@mesh.service.d/20-refresh-metadata.conf",
        mode: 0o644,
        hosts: &["mesh"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-update-inventory@mesh.service.d/20-refresh-metadata.conf"
        ),
    },
    Entry {
        path: "/etc/systemd/system/host-health.service",
        mode: 0o644,
        hosts: &["pbs", "pve", "sentinel"],
        body: include_bytes!("../../files/all/etc/systemd/system/host-health.service"),
    },
    Entry {
        path: "/etc/systemd/system/host-health.timer",
        mode: 0o644,
        hosts: &["pbs", "pve", "sentinel"],
        body: include_bytes!("../../files/all/etc/systemd/system/host-health.timer"),
    },
    Entry {
        path: "/etc/systemd/system/monitor-doh.service",
        mode: 0o644,
        hosts: &["monitor"],
        body: include_bytes!("../../files/all/etc/systemd/system/monitor-doh.service"),
    },
    Entry {
        path: "/etc/systemd/system/monitor-doh.timer",
        mode: 0o644,
        hosts: &["monitor"],
        body: include_bytes!("../../files/all/etc/systemd/system/monitor-doh.timer"),
    },
    Entry {
        path: "/etc/systemd/system/nextcloud-backup-recover.service",
        mode: 0o644,
        hosts: &["nextcloud"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/nextcloud-backup-recover.service"
        ),
    },
    Entry {
        path: "/etc/systemd/system/nextcloud-backup-recover.timer",
        mode: 0o644,
        hosts: &["nextcloud"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/nextcloud-backup-recover.timer"
        ),
    },
    Entry {
        path: "/etc/systemd/system/pbs-recovery.service",
        mode: 0o644,
        hosts: &["pbs"],
        body: include_bytes!("../../files/all/etc/systemd/system/pbs-recovery.service"),
    },
    Entry {
        path: "/etc/systemd/system/pbs-recovery.timer",
        mode: 0o644,
        hosts: &["pbs"],
        body: include_bytes!("../../files/all/etc/systemd/system/pbs-recovery.timer"),
    },
    Entry {
        path: "/etc/systemd/system/pve-backup.service",
        mode: 0o644,
        hosts: &["pve"],
        body: include_bytes!("../../files/all/etc/systemd/system/pve-backup.service"),
    },
    Entry {
        path: "/etc/systemd/system/pve-backup.timer",
        mode: 0o644,
        hosts: &["pve"],
        body: include_bytes!("../../files/all/etc/systemd/system/pve-backup.timer"),
    },
    Entry {
        path: "/etc/systemd/system/sentinel-watch.service",
        mode: 0o644,
        hosts: &["sentinel"],
        body: include_bytes!("../../files/all/etc/systemd/system/sentinel-watch.service"),
    },
    Entry {
        path: "/etc/systemd/system/sentinel-watch.service.d/homelab-secrets.conf",
        mode: 0o644,
        hosts: &["sentinel"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/sentinel-watch.service.d/homelab-secrets.conf"
        ),
    },
    Entry {
        path: "/etc/systemd/system/sentinel-watch.timer",
        mode: 0o644,
        hosts: &["sentinel"],
        body: include_bytes!("../../files/all/etc/systemd/system/sentinel-watch.timer"),
    },
    Entry {
        path: "/etc/systemd/system/storage-detail.service",
        mode: 0o644,
        hosts: &["pve", "sentinel"],
        body: include_bytes!("../../files/all/etc/systemd/system/storage-detail.service"),
    },
    Entry {
        path: "/etc/systemd/system/storage-detail.timer",
        mode: 0o644,
        hosts: &["pve", "sentinel"],
        body: include_bytes!("../../files/all/etc/systemd/system/storage-detail.timer"),
    },
    Entry {
        path: "/opt/homelab-monitoring/host-health.py",
        mode: 0o700,
        hosts: &["pve"],
        body: include_bytes!("../../files/pve/opt/homelab-monitoring/host-health.py"),
    },
    Entry {
        path: "/opt/homelab-monitoring/host-health.py",
        mode: 0o700,
        hosts: &["sentinel"],
        body: include_bytes!(
            "../../files/sentinel/opt/homelab-monitoring/host-health.py"
        ),
    },
    Entry {
        path: "/opt/homelab-monitoring/host-health.py",
        mode: 0o700,
        hosts: &["pbs"],
        body: include_bytes!("../../files/pbs/opt/homelab-monitoring/host-health.py"),
    },
    Entry {
        path: "/opt/homelab-monitoring/storage-detail.py",
        mode: 0o644,
        hosts: &["pve", "sentinel"],
        body: include_bytes!("../../files/all/opt/homelab-monitoring/storage-detail.py"),
    },
    Entry {
        path: "/usr/local/lib/code-server-gist-bridge/gist-bridge/bridge.cjs",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/usr/local/lib/code-server-gist-bridge/gist-bridge/bridge.cjs"
        ),
    },
    Entry {
        path: "/usr/local/lib/code-server-gist-bridge/portable-plan.cjs",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/usr/local/lib/code-server-gist-bridge/portable-plan.cjs"
        ),
    },
    Entry {
        path: "/usr/local/lib/code-server-gist-bridge/portable-source.cjs",
        mode: 0o644,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/usr/local/lib/code-server-gist-bridge/portable-source.cjs"
        ),
    },
    Entry {
        path: "/usr/local/lib/homelab-certificates/distribute.py",
        mode: 0o755,
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/all/usr/local/lib/homelab-certificates/distribute.py"
        ),
    },
    Entry {
        path: "/usr/local/lib/homelab-certificates/receiver.py",
        mode: 0o755,
        hosts: &["adguard", "db", "main", "monitor", "pbs", "pve", "sentinel"],
        body: include_bytes!(
            "../../files/all/usr/local/lib/homelab-certificates/receiver.py"
        ),
    },
    Entry {
        path: "/usr/local/lib/homelab-database-backup/health.py",
        mode: 0o644,
        hosts: &["db"],
        body: include_bytes!(
            "../../files/all/usr/local/lib/homelab-database-backup/health.py"
        ),
    },
    Entry {
        path: "/usr/local/lib/homelab-database-backup/logical_backup.py",
        mode: 0o644,
        hosts: &["db"],
        body: include_bytes!(
            "../../files/all/usr/local/lib/homelab-database-backup/logical_backup.py"
        ),
    },
    Entry {
        path: "/usr/local/lib/homelab-db-provision/activate.py",
        mode: 0o644,
        hosts: &["db"],
        body: include_bytes!(
            "../../files/all/usr/local/lib/homelab-db-provision/activate.py"
        ),
    },
    Entry {
        path: "/usr/local/lib/homelab-db-provision/db_common.py",
        mode: 0o644,
        hosts: &["db"],
        body: include_bytes!(
            "../../files/all/usr/local/lib/homelab-db-provision/db_common.py"
        ),
    },
    Entry {
        path: "/usr/local/lib/homelab-db-provision/phase2.py",
        mode: 0o644,
        hosts: &["db"],
        body: include_bytes!(
            "../../files/all/usr/local/lib/homelab-db-provision/phase2.py"
        ),
    },
    Entry {
        path: "/usr/local/lib/homelab-monitoring/check-adguard-doh.py",
        mode: 0o755,
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/usr/local/lib/homelab-monitoring/check-adguard-doh.py"
        ),
    },
    Entry {
        path: "/usr/local/lib/homelab-monitoring/doh-textfile.py",
        mode: 0o755,
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/usr/local/lib/homelab-monitoring/doh-textfile.py"
        ),
    },
    Entry {
        path: "/usr/local/lib/homelab-monitoring/sentinel_watch.py",
        mode: 0o755,
        hosts: &["sentinel"],
        body: include_bytes!(
            "../../files/all/usr/local/lib/homelab-monitoring/sentinel_watch.py"
        ),
    },
    Entry {
        path: "/usr/local/lib/homelab-pgadmin/doppler_reader.py",
        mode: 0o644,
        hosts: &["db"],
        body: include_bytes!(
            "../../files/all/usr/local/lib/homelab-pgadmin/doppler_reader.py"
        ),
    },
    Entry {
        path: "/usr/local/lib/homelab-pgadmin/run_wsgi.py",
        mode: 0o644,
        hosts: &["db"],
        body: include_bytes!("../../files/all/usr/local/lib/homelab-pgadmin/run_wsgi.py"),
    },
    Entry {
        path: "/usr/local/lib/homelab-secrets/runtime.py",
        mode: 0o755,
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
        body: include_bytes!("../../files/all/usr/local/lib/homelab-secrets/runtime.py"),
    },
    Entry {
        path: "/usr/local/lib/homelab-updates/run.sh",
        mode: 0o755,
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
        body: include_bytes!("../../files/all/usr/local/lib/homelab-updates/run.sh"),
    },
    Entry {
        path: "/usr/local/libexec/homelab-docker-access-health.sh",
        mode: 0o755,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/usr/local/libexec/homelab-docker-access-health.sh"
        ),
    },
    Entry {
        path: "/usr/local/libexec/homelab-edge-cloudflare-ddns.py",
        mode: 0o755,
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/all/usr/local/libexec/homelab-edge-cloudflare-ddns.py"
        ),
    },
    Entry {
        path: "/usr/local/libexec/homelab-logging/log-delivery.py",
        mode: 0o755,
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/usr/local/libexec/homelab-logging/log-delivery.py"
        ),
    },
    Entry {
        path: "/usr/local/libexec/homelab-services-network-guard.py",
        mode: 0o755,
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/usr/local/libexec/homelab-services-network-guard.py"
        ),
    },
    Entry {
        path: "/usr/local/libexec/homelab-vzdump-hook",
        mode: 0o755,
        hosts: &["pve"],
        body: include_bytes!("../../files/all/usr/local/libexec/homelab-vzdump-hook"),
    },
    Entry {
        path: "/usr/local/libexec/nextcloud-backup",
        mode: 0o755,
        hosts: &["nextcloud"],
        body: include_bytes!("../../files/all/usr/local/libexec/nextcloud-backup"),
    },
    Entry {
        path: "/usr/local/sbin/adguard-web-access",
        mode: 0o755,
        hosts: &["adguard", "sentinel"],
        body: include_bytes!("../../files/all/usr/local/sbin/adguard-web-access"),
    },
    Entry {
        path: "/usr/local/sbin/check-adguard-dns",
        mode: 0o755,
        hosts: &["adguard", "sentinel"],
        body: include_bytes!("../../files/all/usr/local/sbin/check-adguard-dns"),
    },
    Entry {
        path: "/usr/local/sbin/check-adguard-doh",
        mode: 0o755,
        hosts: &["adguard", "sentinel"],
        body: include_bytes!("../../files/all/usr/local/sbin/check-adguard-doh"),
    },
    Entry {
        path: "/usr/local/sbin/nut-shutdown-local",
        mode: 0o755,
        hosts: &["sentinel"],
        body: include_bytes!("../../files/all/usr/local/sbin/nut-shutdown-local"),
    },
    Entry {
        path: "/usr/local/sbin/nut-upssched-handler",
        mode: 0o755,
        hosts: &["sentinel"],
        body: include_bytes!("../../files/all/usr/local/sbin/nut-upssched-handler"),
    },
    Entry {
        path: "/usr/local/sbin/pbs-recovery",
        mode: 0o755,
        hosts: &["pbs"],
        body: include_bytes!("../../files/all/usr/local/sbin/pbs-recovery"),
    },
    Entry {
        path: "/usr/local/sbin/pve-backup",
        mode: 0o755,
        hosts: &["pve"],
        body: include_bytes!("../../files/all/usr/local/sbin/pve-backup"),
    },
    Entry {
        path: "/usr/local/sbin/receive-pbs-recovery",
        mode: 0o755,
        hosts: &["sentinel"],
        body: include_bytes!("../../files/all/usr/local/sbin/receive-pbs-recovery"),
    },
    Entry {
        path: "/usr/local/sbin/receive-pve-recovery",
        mode: 0o755,
        hosts: &["sentinel"],
        body: include_bytes!("../../files/all/usr/local/sbin/receive-pve-recovery"),
    },
    Entry {
        path: "/usr/local/sbin/set-code-server-password",
        mode: 0o700,
        hosts: &["main"],
        body: include_bytes!("../../files/all/usr/local/sbin/set-code-server-password"),
    },
];

// Files a release no longer uses: drop-ins folded into their unit and scripts the host tool replaced.
pub(super) const RETIRED: &[(&str, &[&str])] = &[
    (
        "/etc/systemd/system/homelab-app-health.service.d/exec.conf",
        &["db", "edge", "main", "nas", "nextcloud"],
    ),
    (
        "/etc/systemd/system/homelab-container-resources.service.d/exec.conf",
        &["edge", "main"],
    ),
    (
        "/etc/systemd/system/homelab-docker-image-cleanup.service.d/70-rust-backend-1.conf",
        &["edge", "main"],
    ),
    (
        "/etc/systemd/system/homelab-native-resources.service.d/70-rust-backend-1.conf",
        &["db", "main", "nas", "nextcloud"],
    ),
    (
        "/etc/systemd/system/homelab-stack-pins.service.d/70-rust-backend-1.conf",
        &["main"],
    ),
    (
        "/usr/local/sbin/homelab-container-routing",
        &["edge", "main"],
    ),
    (
        "/usr/local/sbin/homelab-monitor-access",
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
];
