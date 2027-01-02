//! Root-only reconciliation over the existing pinned updater connection.
//! Never accept a URL, command, path, raw matcher, or silence ID from the wire.
mod monitor;

use crate::{Result, monitoring};
use homelab_versions::notifications::Policy;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs::OpenOptions, os::unix::fs::OpenOptionsExt, path::Path, time::Duration};

pub(super) const FILE: &str = "/var/lib/sentinel-watch/notifications.json";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    host: String,
    issued: i64,
    policy: Policy,
}

pub(super) async fn apply(request: Request) -> Result<Value> {
    let now = chrono::Utc::now();
    if unsafe { libc::geteuid() } != 0
        || request.host != crate::short_hostname()?
        || !matches!(request.host.as_str(), "monitor" | "sentinel")
        || now.timestamp().abs_diff(request.issued) > 30
        || !request.policy.valid()
        || request
            .policy
            .windows
            .iter()
            .any(|w| w.start > now + chrono::Duration::seconds(90))
    {
        return Err("invalid_notification_policy".into());
    }
    let lock = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open("/run/homelab-notification-policy.lock")?;
    lock.try_lock()?;
    let bytes = serde_json::to_vec(&request.policy)?;
    let digest = hex::encode(Sha256::digest(&bytes));
    let silence = if request.host == "monitor" {
        tokio::time::timeout(Duration::from_secs(7), monitor::sync(&request.policy))
            .await??
    } else {
        let path = Path::new(FILE);
        monitoring::publish(
            path,
            &bytes,
            &monitoring::Output {
                prefix: ".phone-",
                mode: 0o600,
                root_directory: true,
                forbidden: 0o077,
            },
        )?;
        if std::fs::read(path)? != bytes {
            return Err("policy_not_confirmed".into());
        }
        None
    };
    Ok(json!({"host":request.host,"digest":digest,"silence":silence}))
}
