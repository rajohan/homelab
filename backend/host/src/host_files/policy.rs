//! What the host tool may do on its own when a unit's files change or a release drops
//! something, and what it leaves to an operator.

/// Units that are restarted without asking when their unit file or a drop-in changes
/// while they run: collectors, exporters, consoles and the loaders of tables this tool
/// owns. A
/// running unit that is not listed keeps its old definition and is reported as needing
/// a restart, and timers are always restarted, which only re-arms them.
pub(super) const RESTART: &[&str] = &[
    "adguard-web-access.service",
    "adguardhome-sync.service",
    "alertmanager.service",
    "alloy.service",
    "blackbox-exporter.service",
    "grafana-server.service",
    "homelab-container-routing.service",
    "homelab-monitor-access.service",
    // The database console: a restart only signs its users out.
    "homelab-pgadmin.service",
    "loki.service",
    "node-exporter.service",
    "pve-exporter.service",
    "smartctl-exporter.service",
    "victoriametrics.service",
    "vmalert.service",
];

/// `[Service]` settings that systemd takes over into a running unit when it reads the
/// unit files again, or uses only to stop, reload or restart it. A unit whose file or
/// drop-in changes only in these, in comments, in its description or in `[Install]`
/// keeps running as it would start now, so it is not recorded as needing a restart.
pub(super) const IN_PLACE: &[&str] = &[
    "KillSignal",
    "KillMode",
    "FinalKillSignal",
    "RestartKillSignal",
    "SendSIGKILL",
    "SendSIGHUP",
    "TimeoutStopSec",
    "TimeoutAbortSec",
    "ExecStop",
    "ExecStopPost",
    "ExecReload",
    "Restart",
    "RestartSec",
    "RestartSteps",
    "RestartMaxDelaySec",
    "SuccessExitStatus",
    "RestartPreventExitStatus",
    "RestartForceExitStatus",
];

/// Units that their own workflow enables once its conditions hold, so `--apply` never
/// enables them or a unit that starts them: PgBouncer starts only through the database
/// activation.
pub(super) const STAGED: &[&str] = &[
    "homelab-pgbouncer.service",
    // Enabled by hand once an operator has reviewed what the first run would remove.
    "homelab-build-cache-cleanup.timer",
    "homelab-docker-image-cleanup.timer",
];

/// Templates of which every host runs one instance, named after the host. That
/// instance is enabled like a unit of its own.
pub(super) const PER_HOST: &[&str] = &["homelab-update-inventory@.timer"];

/// An account that no release uses any more.
pub(super) struct Account {
    pub(super) name: &'static str,
    pub(super) hosts: &'static [&'static str],
    /// The directory that held only this account's home, removed once it is empty.
    pub(super) parent: Option<&'static str>,
}

/// Reported for as long as the account exists, and removed with its home directory only
/// by `host-files --retire-account NAME`.
pub(super) const RETIRED_ACCOUNTS: &[Account] = &[];
