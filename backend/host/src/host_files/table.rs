// Generated from backend/host/files. One row per file and per set of hosts that share its content.
use super::{Entry, Rollout};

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
    Entry {
        path: "/etc/systemd/system/adguardhome-sync.service.d/homelab-secrets.conf",
        mode: 0o644,
        group: "root",
        hosts: &["adguard"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/adguardhome-sync.service.d/homelab-secrets.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/alertmanager.service.d/homelab-secrets.conf",
        mode: 0o644,
        group: "root",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/alertmanager.service.d/homelab-secrets.conf"
        ),
        rollout: Rollout::Plain,
    },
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
    Entry {
        path: "/etc/systemd/system/alloy.service.d/homelab-secrets.conf",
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
            "../../files/all/etc/systemd/system/alloy.service.d/homelab-secrets.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/grafana-server.service.d/homelab-secrets.conf",
        mode: 0o644,
        group: "root",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/grafana-server.service.d/homelab-secrets.conf"
        ),
        rollout: Rollout::Plain,
    },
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
    Entry {
        path: "/etc/systemd/system/nextcloud-cron.service.d/homelab-secrets.conf",
        mode: 0o644,
        group: "root",
        hosts: &["nextcloud"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/nextcloud-cron.service.d/homelab-secrets.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/nextcloud-shared-scan.service.d/homelab-secrets.conf",
        mode: 0o644,
        group: "root",
        hosts: &["nextcloud"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/nextcloud-shared-scan.service.d/homelab-secrets.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/php8.4-fpm.service.d/homelab-secrets.conf",
        mode: 0o644,
        group: "root",
        hosts: &["nextcloud"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/php8.4-fpm.service.d/homelab-secrets.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/pve-exporter.service",
        mode: 0o644,
        group: "root",
        hosts: &["monitor"],
        body: include_bytes!("../../files/all/etc/systemd/system/pve-exporter.service"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/pve-exporter.service.d/homelab-secrets.conf",
        mode: 0o644,
        group: "root",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/pve-exporter.service.d/homelab-secrets.conf"
        ),
        rollout: Rollout::Plain,
    },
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
    Entry {
        path: "/etc/systemd/system/traefik-edge.service.d/homelab-secrets.conf",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/traefik-edge.service.d/homelab-secrets.conf"
        ),
        rollout: Rollout::Plain,
    },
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
        path: "/etc/systemd/system/code-server-gist-bridge.service",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/code-server-gist-bridge.service"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/systemd/system/code-server-gist-bridge.timer",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/code-server-gist-bridge.timer"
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
    Entry {
        path: "/etc/systemd/system/homelab-dashboard-worker.service.d/release-secrets.conf",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-dashboard-worker.service.d/release-secrets.conf"
        ),
        rollout: Rollout::Plain,
    },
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
    Entry {
        path: "/etc/systemd/system/homelab-dashboard.service.d/release-secrets.conf",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-dashboard.service.d/release-secrets.conf"
        ),
        rollout: Rollout::Plain,
    },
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
    Entry {
        path: "/etc/systemd/system/homelab-edge-ddns.service.d/homelab-secrets.conf",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/homelab-edge-ddns.service.d/homelab-secrets.conf"
        ),
        rollout: Rollout::Plain,
    },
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
    Entry {
        path: "/etc/systemd/system/sentinel-watch.service.d/homelab-secrets.conf",
        mode: 0o644,
        group: "root",
        hosts: &["sentinel"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/sentinel-watch.service.d/homelab-secrets.conf"
        ),
        rollout: Rollout::Plain,
    },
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
    Entry {
        path: "/etc/systemd/system/victoriametrics.service.d/homelab-secrets.conf",
        mode: 0o644,
        group: "root",
        hosts: &["monitor"],
        body: include_bytes!(
            "../../files/all/etc/systemd/system/victoriametrics.service.d/homelab-secrets.conf"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/usr/local/lib/code-server-gist-bridge/gist-bridge/bridge.cjs",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/usr/local/lib/code-server-gist-bridge/gist-bridge/bridge.cjs"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/usr/local/lib/code-server-gist-bridge/portable-plan.cjs",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/usr/local/lib/code-server-gist-bridge/portable-plan.cjs"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/usr/local/lib/code-server-gist-bridge/portable-source.cjs",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!(
            "../../files/all/usr/local/lib/code-server-gist-bridge/portable-source.cjs"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/usr/local/lib/homelab-pgadmin/doppler_reader.py",
        mode: 0o644,
        group: "root",
        hosts: &["db"],
        body: include_bytes!(
            "../../files/all/usr/local/lib/homelab-pgadmin/doppler_reader.py"
        ),
        rollout: Rollout::Plain,
    },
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
        body: include_bytes!("../../files/all/etc/alertmanager/alertmanager-live.yml"),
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
    Entry {
        path: "/etc/alloy/config.alloy",
        mode: 0o644,
        group: "root",
        hosts: &["adguard"],
        body: include_bytes!("../../files/adguard/etc/alloy/config.alloy"),
        rollout: Rollout::Checked {
            check: &["/usr/local/libexec/homelab-logging/alloy", "validate", "{}"],
            unit: "alloy.service",
        },
    },
    Entry {
        path: "/etc/alloy/config.alloy",
        mode: 0o644,
        group: "root",
        hosts: &["pbs"],
        body: include_bytes!("../../files/pbs/etc/alloy/config.alloy"),
        rollout: Rollout::Checked {
            check: &["/usr/local/libexec/homelab-logging/alloy", "validate", "{}"],
            unit: "alloy.service",
        },
    },
    Entry {
        path: "/etc/alloy/config.alloy",
        mode: 0o644,
        group: "root",
        hosts: &["nextcloud"],
        body: include_bytes!("../../files/nextcloud/etc/alloy/config.alloy"),
        rollout: Rollout::Checked {
            check: &["/usr/local/libexec/homelab-logging/alloy", "validate", "{}"],
            unit: "alloy.service",
        },
    },
    Entry {
        path: "/etc/alloy/config.alloy",
        mode: 0o644,
        group: "root",
        hosts: &["nas"],
        body: include_bytes!("../../files/nas/etc/alloy/config.alloy"),
        rollout: Rollout::Checked {
            check: &["/usr/local/libexec/homelab-logging/alloy", "validate", "{}"],
            unit: "alloy.service",
        },
    },
    Entry {
        path: "/etc/alloy/config.alloy",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!("../../files/main/etc/alloy/config.alloy"),
        rollout: Rollout::Checked {
            check: &["/usr/local/libexec/homelab-logging/alloy", "validate", "{}"],
            unit: "alloy.service",
        },
    },
    Entry {
        path: "/etc/alloy/config.alloy",
        mode: 0o644,
        group: "root",
        hosts: &["mesh"],
        body: include_bytes!("../../files/mesh/etc/alloy/config.alloy"),
        rollout: Rollout::Checked {
            check: &["/usr/local/libexec/homelab-logging/alloy", "validate", "{}"],
            unit: "alloy.service",
        },
    },
    Entry {
        path: "/etc/alloy/config.alloy",
        mode: 0o644,
        group: "root",
        hosts: &["db"],
        body: include_bytes!("../../files/db/etc/alloy/config.alloy"),
        rollout: Rollout::Checked {
            check: &["/usr/local/libexec/homelab-logging/alloy", "validate", "{}"],
            unit: "alloy.service",
        },
    },
    Entry {
        path: "/etc/alloy/config.alloy",
        mode: 0o644,
        group: "root",
        hosts: &["edge"],
        body: include_bytes!("../../files/edge/etc/alloy/config.alloy"),
        rollout: Rollout::Checked {
            check: &["/usr/local/libexec/homelab-logging/alloy", "validate", "{}"],
            unit: "alloy.service",
        },
    },
    Entry {
        path: "/etc/alloy/config.alloy",
        mode: 0o644,
        group: "root",
        hosts: &["pve"],
        body: include_bytes!("../../files/pve/etc/alloy/config.alloy"),
        rollout: Rollout::Checked {
            check: &["/usr/local/libexec/homelab-logging/alloy", "validate", "{}"],
            unit: "alloy.service",
        },
    },
    Entry {
        path: "/etc/alloy/config.alloy",
        mode: 0o644,
        group: "root",
        hosts: &["monitor"],
        body: include_bytes!("../../files/monitor/etc/alloy/config.alloy"),
        rollout: Rollout::Checked {
            check: &["/usr/local/libexec/homelab-logging/alloy", "validate", "{}"],
            unit: "alloy.service",
        },
    },
    Entry {
        path: "/etc/alloy/config.alloy",
        mode: 0o644,
        group: "root",
        hosts: &["sentinel"],
        body: include_bytes!("../../files/sentinel/etc/alloy/config.alloy"),
        rollout: Rollout::Checked {
            check: &["/usr/local/libexec/homelab-logging/alloy", "validate", "{}"],
            unit: "alloy.service",
        },
    },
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
        hosts: &["pve", "sentinel"],
        body: include_bytes!(
            "../../files/pve+sentinel/etc/homelab-native-resources.json"
        ),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/homelab-native-resources.json",
        mode: 0o644,
        group: "root",
        hosts: &["db", "nas", "nextcloud"],
        body: include_bytes!(
            "../../files/db+nas+nextcloud/etc/homelab-native-resources.json"
        ),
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
        path: "/etc/nginx/conf.d/mira-computer.conf",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
        body: include_bytes!("../../files/all/etc/nginx/conf.d/mira-computer.conf"),
        rollout: Rollout::Plain,
    },
    Entry {
        path: "/etc/apt/preferences.d/homelab-nut-local",
        mode: 0o644,
        group: "root",
        hosts: &["sentinel"],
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
        hosts: &["pve"],
        body: include_bytes!("../../files/pve/etc/nut/ups.conf"),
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
        hosts: &["pve"],
        body: include_bytes!("../../files/pve/etc/nut/upsd.conf"),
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
        path: "/etc/nut/upssched.conf",
        mode: 0o640,
        group: "nut",
        hosts: &["pve"],
        body: include_bytes!("../../files/pve/etc/nut/upssched.conf"),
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
        path: "/etc/systemd/system/logrotate.timer.d/30-homelab-size-check.conf",
        mode: 0o644,
        group: "root",
        hosts: &["main"],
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

// Files a release no longer uses: drop-ins folded into their unit and scripts the host tool replaced.
pub(super) const RETIRED: &[(&str, &[&str])] = &[
    // The host tool has the inventory sources and update targets of every host built in.
    // Main keeps the file for the runtimes it has installed.
    (
        "/etc/homelab-updates/inventory.json",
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
    (
        "/etc/homelab-updates/software-targets.json",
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
    ("/etc/homelab-native-resources.json", &["main"]),
    (
        "/etc/systemd/system/homelab-native-resources.service",
        &["main"],
    ),
    (
        "/etc/systemd/system/homelab-native-resources.timer",
        &["main"],
    ),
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
    (
        "/usr/local/lib/homelab-monitoring/check-adguard-doh.py",
        &["monitor"],
    ),
    (
        "/usr/local/lib/homelab-monitoring/doh-textfile.py",
        &["monitor"],
    ),
    (
        "/usr/local/lib/homelab-updates/run.sh",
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
    (
        "/usr/local/libexec/homelab-docker-access-health.sh",
        &["main"],
    ),
    (
        "/usr/local/sbin/adguard-web-access",
        &["adguard", "sentinel"],
    ),
    (
        "/usr/local/sbin/check-adguard-dns",
        &["adguard", "sentinel"],
    ),
    (
        "/usr/local/sbin/check-adguard-doh",
        &["adguard", "sentinel"],
    ),
    (
        "/usr/local/libexec/homelab-edge-cloudflare-ddns.py",
        &["edge"],
    ),
    (
        "/usr/local/libexec/homelab-services-network-guard.py",
        &["main"],
    ),
    ("/usr/local/lib/homelab-database-backup/health.py", &["db"]),
    (
        "/usr/local/lib/homelab-database-backup/logical_backup.py",
        &["db"],
    ),
    ("/usr/local/lib/homelab-db-provision/activate.py", &["db"]),
    ("/usr/local/lib/homelab-db-provision/db_common.py", &["db"]),
    ("/usr/local/lib/homelab-db-provision/phase2.py", &["db"]),
    // Python wrote these when the provisioning scripts were last imported.
    (
        "/usr/local/lib/homelab-db-provision/__pycache__/db_common.cpython-313.pyc",
        &["db"],
    ),
    (
        "/usr/local/lib/homelab-db-provision/__pycache__/phase2.cpython-313.pyc",
        &["db"],
    ),
    (
        "/opt/homelab-monitoring/host-health.py",
        &["pbs", "pve", "sentinel"],
    ),
    (
        "/opt/homelab-monitoring/storage-detail.py",
        &["pve", "sentinel"],
    ),
    (
        "/usr/local/lib/homelab-monitoring/sentinel_watch.py",
        &["sentinel"],
    ),
    (
        "/usr/local/libexec/homelab-logging/log-delivery.py",
        &["monitor"],
    ),
    (
        "/usr/local/lib/homelab-certificates/distribute.py",
        &["edge"],
    ),
    (
        "/usr/local/lib/homelab-certificates/receiver.py",
        &["adguard", "db", "main", "monitor", "pbs", "pve", "sentinel"],
    ),
    (
        "/usr/local/lib/homelab-secrets/runtime.py",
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
    ("/usr/local/sbin/set-code-server-password", &["main"]),
    ("/usr/local/libexec/nextcloud-backup", &["nextcloud"]),
    ("/usr/local/sbin/pbs-recovery", &["pbs"]),
    ("/usr/local/sbin/pve-backup", &["pve"]),
    ("/usr/local/sbin/receive-pbs-recovery", &["sentinel"]),
    ("/usr/local/sbin/receive-pve-recovery", &["sentinel"]),
    (
        "/etc/sudoers.d/90-openclaw-homelab",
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
