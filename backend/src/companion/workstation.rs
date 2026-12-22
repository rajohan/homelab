//! Operator-owned features require a current, connected Windows pairing.
use super::device;
use crate::{Empty, Error};
use homelab_browser::wire::ssh::{Hosts, Reply};
use serde_json::Value;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

pub(crate) fn owner() -> Option<String> {
    std::env::var("HOMELAB_MIRA_DASHBOARD_OWNER")
        .ok()
        .filter(|v| !v.trim().is_empty())
}

pub(super) async fn connected(
    db: &mut PgConnection,
    account: &str,
    computer: Uuid,
) -> Result<(), Error> {
    sqlx::query("SELECT id FROM mira_computers WHERE id=$1 AND owner=$2 AND state='paired' AND platform='win32'
        AND companion_version=$3 AND connection_expires_at>clock_timestamp() AND expires_at>clock_timestamp() FOR UPDATE")
        .bind(computer).bind(account).bind(env!("CARGO_PKG_VERSION")).fetch_optional(db).await?
        .ok_or_else(||Error::precondition("Connect the current Homelab for Windows app first."))?;
    Ok(())
}

pub(super) async fn ssh_hosts(
    pool: &PgPool,
    token: &str,
    input: Value,
) -> Result<Value, Error> {
    let _: Empty = serde_json::from_value(input)?;
    let mut tx = pool.begin().await?;
    let (computer, account) = device::require(&mut tx, token, None).await?;
    if owner().as_deref() != Some(&account) {
        return Err(device::refused());
    }
    connected(&mut tx, &account, computer).await?;
    let hosts = std::env::var("HOMELAB_MIRA_COMPUTER_SSH_HOSTS")
        .ok()
        .filter(|s| s.len() <= 4096)
        .and_then(|s| serde_json::from_str::<Hosts>(&s).ok())
        .filter(Hosts::valid)
        .ok_or_else(|| Error::precondition("Check the trusted computer host keys."))?;
    crate::event_as(
        &mut tx,
        &account,
        &format!("computer:{computer}"),
        "computer.ssh_hosts",
        &computer.to_string(),
    )
    .await?;
    tx.commit().await?;
    Ok(serde_json::to_value(Reply { computer, hosts })?)
}
