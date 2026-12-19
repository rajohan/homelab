//! One decision for admission and the inventory, using the same idempotency keys.
use super::{Driver, Target, selection};
use crate::{
    Error,
    ops::updates::{APT_REVIEW, NEXTCLOUD_NOT_OFFERED, REVIEW},
};
use serde_json::Value;
use sqlx::{Postgres, Row};
use std::collections::HashMap;

/// Nextcloud may withdraw a release before installation, then offer it again.
const OFFER_RETRIES: usize = 24;
pub(super) const DEPENDENCY: &str = "An APT dependency needs manual review.";
pub(super) const WAITING: &str = "Waiting for another Samba installation on this host.";
const QUEUED: &str = "Automatic installation queued.";
const RUNNING: &str = "Automatic installation in progress.";

pub(super) struct Keys<'a> {
    target: &'a str,
    item: &'a Value,
    current: Vec<String>,
    previous: Vec<String>,
}

pub(super) struct Attempt {
    reason: &'static str,
    refused: bool,
    withdrawn: bool,
    target: Option<String>,
    item: Option<String>,
}

impl<'a> Keys<'a> {
    pub(super) fn new(target: &'a Target, item: &'a Value) -> Self {
        let (key, previous) = selection::automatic_keys(target, item);
        let mut current = vec![key];
        if matches!(&target.driver, Driver::Native { release, .. } if release == "nextcloud")
        {
            for n in 1..=OFFER_RETRIES {
                current.push(format!("{}:offered-{n}", current[0]));
            }
        }
        Self {
            target: &target.id,
            item,
            current,
            previous,
        }
    }

    pub(super) fn all(&self) -> impl Iterator<Item = &str> {
        self.current
            .iter()
            .chain(&self.previous)
            .map(String::as_str)
    }

    /// APT resolves overlapping Samba transactions even when a different package
    /// is selected. Account for all reported members, including those off-page.
    pub(super) fn samba(target: &'a Target, report: &'a Value) -> Vec<Self> {
        report["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|item| {
                item["status"] == "available" && homelab_versions::samba_candidate(item)
            })
            .map(|item| Self::new(target, item))
            .collect()
    }

    pub(super) fn next(
        &self,
        history: &HashMap<String, Attempt>,
        samba: &[Self],
    ) -> Result<(&str, bool), &'static str> {
        let next = self.individual(history)?;
        if homelab_versions::samba_candidate(self.item) {
            for peer in samba {
                match peer.individual(history) {
                    Ok(_) => {}
                    Err(QUEUED | RUNNING) => return Err(WAITING),
                    Err(DEPENDENCY) => return Err(DEPENDENCY),
                    Err(_) => {
                        return Err(
                            "Check the previous Samba job before updating related packages.",
                        );
                    }
                }
            }
        }
        Ok(next)
    }

    /// The current planner never gets a second attempt. A previous planner
    /// must have refused this exact automatic request before touching dpkg.
    fn individual(
        &self,
        history: &HashMap<String, Attempt>,
    ) -> Result<(&str, bool), &'static str> {
        let mut retry = false;
        let mut unused = None;
        for key in &self.current {
            match history.get(key) {
                Some(a) if self.current.len() > 1 && a.withdrawn => retry = true,
                Some(a) => return Err(a.reason),
                None if unused.is_none() => unused = Some(key.as_str()),
                None => {}
            }
        }
        for key in &self.previous {
            if let Some(a) = history.get(key) {
                if !a.refused
                    || a.target.as_deref() != Some(self.target)
                    || a.item.as_deref() != self.item["id"].as_str()
                {
                    return Err(a.reason);
                }
                retry = true;
            }
        }
        Ok((
            unused.ok_or("Nextcloud stopped offering this release too many times.")?,
            retry,
        ))
    }
}

/// Fetch a whole page at once. Do not treat a timeout, an operator cancellation,
/// a missing audit record or a generic failure as proof of a safe retry.
pub(super) async fn read<'c>(
    db: impl sqlx::Executor<'c, Database = Postgres>,
    keys: &[&str],
) -> Result<HashMap<String, Attempt>, Error> {
    if keys.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query(r#"
        SELECT idempotency_key, state, payload->>'target' AS target, payload->>'item' AS item,
            state='cancelled' AND message IS NOT DISTINCT FROM $2 AS review,
            NOT cancel_requested AND NOT retry_safe AND attempt=1 AND attempt_limit=1
                AND requested_by='system:automatic-updates'
                AND payload->'automatic' IS NOT DISTINCT FROM 'true'::jsonb
                AND action IS NOT DISTINCT FROM 'updates.install.'||(payload->>'target')
                AND ((state='cancelled' AND message IS NOT DISTINCT FROM $2)
                    OR (state='failed' AND idempotency_key NOT LIKE '%:apt-plan-v3'))
                AND EXISTS (SELECT FROM operation_audit WHERE target=r.id::text
                    AND action='jobs.progress' AND message=$3) AS refused,
            state='failed' AND EXISTS (SELECT FROM operation_audit WHERE target=r.id::text
                AND action='jobs.progress' AND message=$4) AS withdrawn
        FROM job_runs r WHERE idempotency_key=ANY($1)"#)
        .bind(keys).bind(REVIEW).bind(APT_REVIEW).bind(NEXTCLOUD_NOT_OFFERED)
        .fetch_all(db).await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let reason = match r.get::<&str, _>("state") {
                "queued" => QUEUED,
                "running" => RUNNING,
                "succeeded" => "Already installed automatically. Refresh the inventory.",
                "cancelled" if r.get("review") => DEPENDENCY,
                "cancelled" => {
                    "Automatic installation cancelled. Check the job before retrying."
                }
                "timed_out" => "Installation timed out. Verify the host before retrying.",
                _ => "Automatic installation failed. Check the job before retrying.",
            };
            (
                r.get("idempotency_key"),
                Attempt {
                    reason,
                    refused: r.get("refused"),
                    withdrawn: r.get("withdrawn"),
                    target: r.get("target"),
                    item: r.get("item"),
                },
            )
        })
        .collect())
}
