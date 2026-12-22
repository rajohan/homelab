//! Browser-only approval of a key supplied independently by a connected PC.
#[cfg(target_os = "linux")]
mod remote;
#[cfg(target_os = "linux")]
pub(super) use remote::apply;

use super::{relay, wire::HostRequest};
use crate::{Caller, Error, companion::workstation};
use axum::{Extension, Json, http::StatusCode, response::Response};
use homelab_browser::wire::ssh::{ALIASES, Hosts, valid_fingerprint};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "SshAccessRequest")]
pub(crate) enum Request {
    Inspect {},
    Grant {
        computer: Uuid,
        offer: Uuid,
        fingerprint: String,
        hosts: Vec<String>,
    },
    Revoke {
        computer: Uuid,
        fingerprint: String,
        hosts: Vec<String>,
    },
}

impl Request {
    fn targets(&self) -> Vec<&str> {
        match self {
            Self::Inspect {} => ALIASES.to_vec(),
            Self::Grant { hosts, .. } | Self::Revoke { hosts, .. } => {
                hosts.iter().map(String::as_str).collect()
            }
        }
    }

    fn change(&self) -> Option<(&'static str, Uuid, &str)> {
        match self {
            Self::Inspect {} => None,
            Self::Grant {
                computer,
                fingerprint,
                ..
            } => Some(("grant", *computer, fingerprint)),
            Self::Revoke {
                computer,
                fingerprint,
                ..
            } => Some(("revoke", *computer, fingerprint)),
        }
    }

    fn valid(&self) -> bool {
        let Some((_, computer, fingerprint)) = self.change() else {
            return true;
        };
        let hosts = self.targets();
        !computer.is_nil()
            && !hosts.is_empty()
            && hosts.len() <= ALIASES.len()
            && hosts
                .iter()
                .enumerate()
                .all(|(i, a)| ALIASES.contains(a) && !hosts[..i].contains(a))
            && valid_fingerprint(fingerprint)
    }
}

/// A request on the private socket. Only the paired receiver can supply the key.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Task {
    request: Request,
    trusted: Hosts,
    public_key: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[schemars(rename = "SshAccessReport")]
pub(crate) struct Report {
    hosts: Vec<Entry>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[schemars(rename = "SshAccessHost")]
struct Entry {
    alias: String,
    status: Status,
    keys: Vec<Key>,
}

#[derive(Deserialize, Serialize, JsonSchema, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "SshAccessStatus")]
enum Status {
    Ready,
    External,
    Conflict,
    Unavailable,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[schemars(rename = "SshAccessKey")]
struct Key {
    computer: Uuid,
    fingerprint: String,
}

// One operator action at a time. Never retry a write after an ambiguous reply.
static ACTIVE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn reserve(
    request: &Request,
) -> Result<tokio::sync::MutexGuard<'static, ()>, Error> {
    let busy = || Error::conflict("Another SSH check is in progress.");
    if matches!(request, Request::Inspect {}) {
        // Closing Settings cancels the HTTP request, but the terminal host
        // can still be checking a slow target for up to 14 seconds.
        tokio::time::timeout(std::time::Duration::from_secs(18), ACTIVE.lock())
            .await
            .map_err(|_| busy())
    } else {
        ACTIVE.try_lock().map_err(|_| busy())
    }
}

pub(super) async fn manage(
    Extension(caller): Extension<Caller>,
    Extension(pool): Extension<PgPool>,
    body: Result<Json<Request>, axum::extract::rejection::JsonRejection>,
) -> Result<Response, Error> {
    let Caller::Browser(who) = caller else {
        return Err(Error::forbidden("Sign in to manage SSH access."));
    };
    if workstation::owner().as_deref() != Some(&who.owner) {
        return Err(Error::forbidden(
            "Only the configured computer owner can manage SSH access.",
        ));
    }
    let request = body
        .map_err(|_| Error::bad("Invalid SSH access request."))?
        .0;
    if !request.valid() {
        return Err(Error::bad("Check the SSH key and host selection."));
    }
    let active = reserve(&request).await?;
    who.revalidate(true).await?;
    let trusted = workstation::trusted_hosts()?;
    let mut tx = pool.begin().await?;
    let public_key = if let Request::Grant {
        computer,
        offer,
        fingerprint,
        ..
    } = &request
    {
        Some(
            workstation::take_offer(&mut tx, &who.owner, *computer, *offer, fingerprint)
                .await?,
        )
    } else {
        None
    };
    if let Some((action, computer, fingerprint)) = request.change() {
        for alias in request.targets() {
            audit(
                &mut tx,
                &who.owner,
                alias,
                action,
                &format!("Requested for {computer} ({fingerprint})"),
            )
            .await?;
        }
    }
    tx.commit().await?;
    let owner = who.owner.clone();
    let message = HostRequest::SshAccess {
        owner: owner.clone(),
        token: who.token().to_owned(),
        task: Box::new(Task {
            request,
            trusted,
            public_key,
        }),
    };
    // Finish recording partial results even if the operator closes Settings.
    let report = tokio::spawn(async move {
        let _guard = active;
        let result = relay::ssh_access(&message).await;
        if let HostRequest::SshAccess { task, .. } = &message
            && let Some((action, computer, fingerprint)) = task.request.change()
        {
            let mut tx = pool.begin().await?;
            for alias in task.request.targets() {
                let outcome = match result
                    .as_ref()
                    .ok()
                    .and_then(|report| report.hosts.iter().find(|h| h.alias == alias))
                    .map(|h| h.status)
                {
                    Some(Status::Ready) => "Confirmed",
                    Some(Status::External) => "Key managed outside Homelab",
                    Some(Status::Conflict) => "Conflicting host configuration",
                    _ => "Unconfirmed",
                };
                audit(
                    &mut tx,
                    &owner,
                    alias,
                    action,
                    &format!("{outcome} for {computer} ({fingerprint})"),
                )
                .await?;
            }
            tx.commit().await?;
        }
        result
    })
    .await
    .map_err(|_| {
        Error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Check SSH access again.".into(),
        )
    })??;
    Ok(relay::reply(StatusCode::OK, &report))
}

async fn audit(
    tx: &mut sqlx::PgConnection,
    owner: &str,
    alias: &str,
    action: &str,
    message: &str,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO operation_audit(id, actor, action, target, message, created_at)
        VALUES ($1, $2, $3, $4, $5, clock_timestamp())",
    )
    .bind(Uuid::now_v7())
    .bind(owner)
    .bind(format!("computer.ssh_{action}"))
    .bind(alias)
    .bind(message)
    .execute(tx)
    .await?;
    Ok(())
}
