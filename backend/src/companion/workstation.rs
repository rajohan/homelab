//! Operator-owned features require a current, connected Windows pairing.
use super::device;
use crate::Error;
use homelab_browser::wire::ssh::{Hosts, Offer, Reply, Request, fingerprint};
use serde_json::Value;
use sqlx::{PgConnection, PgPool};
use std::{
    collections::BTreeMap,
    sync::Mutex,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub(crate) fn owner() -> Option<String> {
    std::env::var("HOMELAB_MIRA_DASHBOARD_OWNER")
        .ok()
        .filter(|v| !v.trim().is_empty())
}

async fn connection(
    db: &mut PgConnection,
    account: &str,
    computer: Uuid,
) -> Result<Uuid, Error> {
    sqlx::query_scalar("SELECT connection_id FROM mira_computers WHERE id=$1 AND owner=$2 AND state='paired' AND platform='win32'
        AND companion_version=$3 AND connection_expires_at>clock_timestamp() AND expires_at>clock_timestamp() FOR UPDATE")
        .bind(computer).bind(account).bind(env!("CARGO_PKG_VERSION")).fetch_optional(db).await?
        .ok_or_else(||Error::precondition("Connect the current Homelab for Windows app first."))
}

pub(super) async fn connected(
    db: &mut PgConnection,
    account: &str,
    computer: Uuid,
) -> Result<(), Error> {
    connection(db, account, computer).await.map(drop)
}

pub(crate) fn trusted_hosts() -> Result<Hosts, Error> {
    std::env::var("HOMELAB_MIRA_COMPUTER_SSH_HOSTS")
        .ok()
        .filter(|s| s.len() <= 4096)
        .and_then(|s| serde_json::from_str::<Hosts>(&s).ok())
        .filter(Hosts::valid)
        .ok_or_else(|| Error::precondition("Check the trusted computer host keys."))
}

// The private receiver and the operator API live in the same Dashboard process.
// A restart, reconnect or second request invalidates an unapproved offer. The
// managed files on the hosts remain authoritative even after losing this PC.
struct Pending {
    id: Uuid,
    connection: Uuid,
    key: String,
    fingerprint: String,
    expires: Instant,
}

static OFFERS: Mutex<BTreeMap<Uuid, Pending>> = Mutex::new(BTreeMap::new());

fn pending() -> std::sync::MutexGuard<'static, BTreeMap<Uuid, Pending>> {
    let mut offers = OFFERS.lock().expect("Windows SSH offers");
    let now = Instant::now();
    offers.retain(|_, p| p.expires > now);
    offers
}

pub(super) async fn ssh_hosts(
    pool: &PgPool,
    token: &str,
    input: Value,
) -> Result<Value, Error> {
    let request: Request = serde_json::from_value(input)?;
    let mut tx = pool.begin().await?;
    let (computer, account) = device::require(&mut tx, token, None).await?;
    if owner().as_deref() != Some(&account) || request.computer != computer {
        return Err(device::refused());
    }
    let connection = connection(&mut tx, &account, computer).await?;
    let hosts = trusted_hosts()?;
    let proposed = if let Some(key) = request.public_key {
        let fingerprint = fingerprint(&key).ok_or_else(device::refused)?;
        if hosts.0.values().any(|host| host.key == key) {
            return Err(device::refused());
        }
        Some(Pending {
            id: Uuid::new_v4(),
            connection,
            key,
            fingerprint,
            expires: Instant::now() + Duration::from_secs(600),
        })
    } else {
        None
    };
    crate::event_as(
        &mut tx,
        &account,
        &format!("computer:{computer}"),
        if proposed.is_some() {
            "computer.ssh_requested"
        } else {
            "computer.ssh_hosts"
        },
        &computer.to_string(),
    )
    .await?;
    tx.commit().await?;
    let mut offers = pending();
    if let Some(proposal) = proposed {
        offers.insert(computer, proposal);
    }
    let offer = offers
        .get(&computer)
        .filter(|p| p.connection == connection)
        .map(|p| Offer {
            id: p.id,
            fingerprint: p.fingerprint.clone(),
        });
    Ok(serde_json::to_value(Reply {
        computer,
        hosts,
        offer,
    })?)
}

/// Consume exactly the fingerprint shown by the foreground PC, while its
/// pairing is locked. No browser request or stored audit row supplies a key.
pub(crate) async fn take_offer(
    db: &mut PgConnection,
    account: &str,
    computer: Uuid,
    id: Uuid,
    expected: &str,
) -> Result<String, Error> {
    let connection = connection(db, account, computer).await?;
    let mut offers = pending();
    if let Some(p) = offers.get(&computer)
        && p.connection == connection
        && p.id == id
        && p.fingerprint == expected
    {
        return Ok(offers.remove(&computer).expect("checked offer").key);
    }
    Err(Error::conflict(
        "This request expired or changed. Request access again on the PC.",
    ))
}
