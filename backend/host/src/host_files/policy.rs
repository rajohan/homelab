//! What the host tool may do on its own when a unit's files change or a release drops
//! something, and what it leaves to an operator.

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
    // Only enable after verifying and enrolling this gateway. Respect an operator's pause.
    "homelab-meshnet-recovery.timer",
    // Enabled by hand once an operator has reviewed what the first run would remove.
    "homelab-build-cache-cleanup.timer",
    "homelab-docker-image-cleanup.timer",
    "homelab-kernel-cleanup.timer",
    "homelab-rollback-cleanup.timer",
    "homelab-trash-cleanup@.timer",
    // Enabled by the setup an operator runs on the dashboard's Security page, which
    // installs CrowdSec first.
    "crowdsec.service",
    "homelab-security-guard.timer",
    "homelab-security-sync.timer",
    // Receiving syslog requires a separate decision on Monitor and the gateway.
    "homelab-unifi-threats.service",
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
