//! The scripts, systemd units and configuration that belong to a host ship inside this
//! binary, so a host tool update also brings them up to date.
#![cfg_attr(not(unix), expect(dead_code))]
#[cfg(unix)]
mod bootstrap;
mod needs;
mod plan;
pub(crate) use plan::plan;
mod policy;
mod table;
pub(crate) use table::ALL;
#[cfg(unix)]
mod units;
#[cfg(unix)]
mod write;

use crate::Result;
use serde_json::Value;

mod manifest;
pub(crate) use manifest::catalog;
use manifest::{Entry, Rollout};

pub(crate) enum Action<'a> {
    Report,
    Apply,
    Retry,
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
        Action::Report => write::sync(write::Mode::Report).await,
        Action::Apply => write::sync(write::Mode::Apply).await,
        Action::Retry => write::sync(write::Mode::Retry).await,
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
