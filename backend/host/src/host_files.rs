//! The scripts, systemd units and configuration that belong to a host ship inside this
//! binary, so a host tool update also brings them up to date.
#![cfg_attr(not(unix), expect(dead_code))]
#[cfg(unix)]
mod bootstrap;
mod needs;
mod policy;
mod table;
#[cfg(unix)]
mod units;
#[cfg(unix)]
mod write;

use crate::Result;
use serde_json::Value;

/// How a file reaches the host.
pub(super) enum Rollout {
    /// Written by every `--apply`.
    Plain,
    /// Written by every `--apply` once `check` accepts the new content (`{}` is its path).
    /// `unit` is then reloaded or restarted if it is running.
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
    path: &'static str,
    mode: u32,
    group: &'static str,
    hosts: &'static [&'static str],
    body: &'static [u8],
    rollout: Rollout,
}

pub(crate) enum Action<'a> {
    Report,
    Apply,
    ApplyGuarded(&'a str),
    Restore(&'a str),
    /// Restarts a unit that still runs with the files of an earlier release.
    Restart(&'a str),
    /// Has systemd read changed unit files, for a restart that something else does.
    Reload,
    /// Removes an account the release retired.
    RetireAccount(&'a str),
    /// Prepares a rebuilt host: accounts, directories, diversions, then the files.
    Bootstrap,
}

#[cfg(unix)]
pub(crate) async fn run(action: Action<'_>) -> Result<Value> {
    match action {
        Action::Report => write::sync(false, false).await,
        Action::Apply => write::sync(true, false).await,
        Action::ApplyGuarded(path) => write::guarded(path).await,
        Action::Restore(path) => write::restore(path).await,
        Action::Restart(unit) => write::restart(unit).await,
        Action::Reload => write::reloaded().await,
        Action::RetireAccount(name) => write::retire_account(name).await,
        Action::Bootstrap => bootstrap::run().await,
    }
}

#[cfg(not(unix))]
pub(crate) async fn run(_: Action<'_>) -> Result<Value> {
    Err("host_files_require_linux".into())
}
