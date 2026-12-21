//! Check Edge without granting the worker access to Edge, GitHub writes or a
//! model. A confirmed change is an event for an explicitly enabled improvement.
use super::{
    Publication, http, publish_notification,
    registry::Definition,
    runtime::{Registry, claims::Claim},
};
use crate::Error;
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool, types::Json};
use uuid::Uuid;

mod edge;
mod ranges;

pub(super) const JOB: &str = "homelab.cloudflare";

pub(super) fn register(entries: &mut Registry) -> Result<(), Error> {
    Definition {
        key: JOB.into(),
        label: "Check Cloudflare IP ranges".into(),
        description: "Compare the Edge source and proxy lists with Cloudflare.".into(),
        resource_class: "network".into(),
        resource_keys: vec![format!("snapshot:{JOB}")],
        capability: "updates:refresh".into(),
        timeout_ms: 30_000,
        attempt_limit: 3,
        retry_safe: true,
        interval_seconds: Some(86_400),
        admission: None,
    }
    .register(entries)
}

#[derive(Serialize, Deserialize)]
struct Observation {
    ranges: Vec<String>,
    fingerprint: String,
    episode: Option<Uuid>,
    dispatched: bool,
}

pub(super) async fn check(pool: &PgPool, claim: &Claim) -> Result<(), Error> {
    super::empty(&claim.payload)?;
    claim
        .progress(
            pool,
            "Checking Cloudflare IPv4 and IPv6 against the public IP API.",
        )
        .await?;
    let ranges = ranges::published().await?;
    let owner = std::env::var("HOMELAB_MIRA_DASHBOARD_OWNER")
        .ok()
        .filter(|s| !s.trim().is_empty());
    report(pool, claim, owner.as_deref(), ranges).await
}

async fn report(
    pool: &PgPool,
    claim: &Claim,
    owner: Option<&str>,
    ranges: Vec<String>,
) -> Result<(), Error> {
    let changes = edge::plan(&ranges)?;
    let mut ordered: Vec<_> = ranges.iter().collect();
    ordered.sort_unstable();
    let fingerprint = http::hash_identity(&(
        owner,
        &ordered,
        changes.iter().map(|c| c.before).collect::<Vec<_>>(),
    ))?;
    let mut tx = claim.transaction(pool).await?;
    if let Some(owner) = owner {
        crate::mira::lock_controls(&mut tx, owner).await?;
    }
    let previous = sqlx::query_scalar::<_, Json<Observation>>(
        "SELECT value FROM operation_snapshots WHERE key=$1 FOR UPDATE",
    )
    .bind(JOB)
    .fetch_optional(&mut *tx)
    .await?;
    let mut observation = Observation {
        ranges,
        fingerprint,
        episode: None,
        dispatched: false,
    };
    if changes.is_empty() {
        claim.summary(&format!(
            "Both Edge lists match all {} Cloudflare ranges.",
            observation.ranges.len()
        ))?;
    } else {
        // A deployment can change one list or both. Keep an unchanged episode
        // even when upstream changes order or an operator runs the check again.
        let same = previous.filter(|p| p.fingerprint == observation.fingerprint);
        let episode = same
            .as_ref()
            .and_then(|p| p.episode)
            .unwrap_or_else(Uuid::now_v7);
        if let Some(Json(old)) = same {
            observation = old;
        } else {
            let recipient = owner.map(|id| format!("human:{id}"));
            let notice = Publication {
                key: episode.to_string(),
                title: "Cloudflare ranges changed".into(),
                message: "Review the Edge allow list and trusted proxies together."
                    .into(),
                severity: "warning".into(),
                destination: Some("jobs".into()),
            };
            publish_notification(&mut tx, JOB, &notice, recipient.as_deref()).await?;
        }
        observation.episode = Some(episode);
        if !observation.dispatched
            && let Some(owner) = owner
        {
            observation.dispatched = crate::mira::cloudflare_event(
                &mut tx,
                owner,
                episode,
                &observation.ranges,
            )
            .await?;
        }
        claim.summary(if observation.dispatched {
            "Edge ranges differ. A Cloudflare review was requested in Automations."
        } else {
            "Edge ranges differ. Review the lists or enable review in Automations."
        })?;
    }
    sqlx::query("INSERT INTO operation_snapshots(key,value,captured_at) VALUES($1,$2,clock_timestamp())
        ON CONFLICT(key) DO UPDATE SET value=excluded.value,captured_at=excluded.captured_at")
        .bind(JOB).bind(Json(observation)).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

pub(crate) enum Review {
    Superseded,
    AwaitingCheck,
    Current(Vec<String>),
}

/// A failed check prevents work without ending the last confirmed difference.
pub(crate) async fn current(db: &mut PgConnection, event: Uuid) -> Result<Review, Error> {
    let saved=sqlx::query_as::<_,(Json<Observation>,bool)>(
        "SELECT s.value,s.captured_at BETWEEN clock_timestamp()-interval '24 hours' AND clock_timestamp()
         AND NOT EXISTS (SELECT FROM job_runs j WHERE j.action=$1 AND j.state IN ('failed','timed_out')
             AND j.finished_at>s.captured_at)
         FROM operation_snapshots s JOIN mira_events e ON e.source_key=s.value->>'episode'
         WHERE s.key=$1 AND e.id=$2 AND e.kind='cloudflare_changed'")
        .bind(JOB).bind(event).fetch_optional(db).await?;
    Ok(match saved {
        Some((Json(observation), true)) => Review::Current(observation.ranges),
        Some((_, false)) => Review::AwaitingCheck,
        None => Review::Superseded,
    })
}

/// Reject stale base files, unrelated edits, and proposals that update only
/// one of the two copies while the other one still needs changing.
pub(crate) fn verify<'a>(
    ranges: &[String],
    files: impl Iterator<Item = (&'a str, Option<&'a str>, Option<&'a str>)>,
) -> Result<(), Error> {
    let plan = edge::plan(ranges)?;
    let supplied = files.collect::<Vec<_>>();
    if plan.is_empty()
        || plan.len() != supplied.len()
        || !plan.iter().all(|edit| {
            supplied.contains(&(
                edit.path,
                Some(&super::sha256(edit.before.as_bytes())),
                Some(edit.after.as_str()),
            ))
        })
    {
        return Err(Error::bad(
            "Submit only the exact Cloudflare range changes for the current Edge files.",
        ));
    }
    Ok(())
}
