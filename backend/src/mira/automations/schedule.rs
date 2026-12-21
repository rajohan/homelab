use super::{conditions::Conditions, *};
use crate::ops::schedules::Schedule;
use std::collections::BTreeSet;

#[derive(
    Serialize, Deserialize, JsonSchema, Clone, Copy, Eq, PartialEq, Ord, PartialOrd,
)]
#[serde(rename_all = "snake_case")]
pub(super) enum Event {
    Agentmail,
    CloudflareChanged,
    TaskDue,
    TaskChanged,
    /// An operator conversation that has gone quiet with new messages since it was
    /// last reviewed.
    ChatIdle,
    IncidentOpened,
    IncidentResolved,
    JobFailed,
    ApplicationUnhealthy,
    BackupFailed,
    SecurityUpdate,
    StorageThreshold,
    ConfigurationDrift,
}
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase", tag = "kind", deny_unknown_fields)]
pub(super) enum Trigger {
    Once {
        at: DateTime<Utc>,
    },
    Event {
        event: Event,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        conditions: Option<Conditions>,
    },
}
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub(super) enum MiraSchedule {
    Recurring(Schedule),
    Trigger(Trigger),
}
impl MiraSchedule {
    /// A conversation review is given the conversation's messages, which only a memory
    /// automation may receive.
    pub(super) fn for_kind(&self, kind: &Kind) -> Result<(), Error> {
        if let Self::Trigger(Trigger::Event { event, conditions }) = self {
            event.validate(conditions.as_ref())?;
            if matches!(kind, Kind::Improvement) && *event != Event::CloudflareChanged {
                return Err(Error::bad(
                    "Code changes need a timed schedule or a Cloudflare review.",
                ));
            }
            if *event == Event::CloudflareChanged && !matches!(kind, Kind::Improvement) {
                return Err(Error::bad(
                    "Cloudflare changes require an improvement automation.",
                ));
            }
            if *event == Event::ChatIdle && !matches!(kind, Kind::Memory) {
                return Err(Error::bad(
                    "Only a memory automation can review an idle conversation.",
                ));
            }
            if event.operation().is_some() && !matches!(kind, Kind::Summary) {
                return Err(Error::bad(
                    "Operational events require a read-only summary automation.",
                ));
            }
        }
        Ok(())
    }
    pub(super) fn flow(&self) -> Option<Versioned> {
        match self {
            Self::Trigger(Trigger::Event {
                conditions: Some(c),
                ..
            }) => c.flow,
            _ => None,
        }
    }

    pub(super) fn once(&self) -> bool {
        matches!(self, Self::Trigger(Trigger::Once { .. }))
    }
    pub(super) fn next(
        &self,
        after: DateTime<Utc>,
        anchor: DateTime<Utc>,
    ) -> Result<Option<DateTime<Utc>>, Error> {
        match self {
            Self::Trigger(Trigger::Once { at }) => Ok((*at > after).then_some(*at)),
            Self::Trigger(Trigger::Event { .. }) => Ok(None),
            Self::Recurring(schedule) => Ok(Some(schedule.next_in(
                after,
                anchor,
                chrono_tz::Europe::Oslo,
            )?)),
        }
    }
}

/// Advance each recurrence from its previous anchor, and persist its new run in the same
/// transaction. A one-time occurrence waits through temporary queue or model unavailability.
pub(crate) async fn tick(pool: &PgPool) -> Result<usize, Error> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('homelab:mira:scheduler',0))",
    )
    .execute(&mut *tx)
    .await?;
    let now: DateTime<Utc> = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(&mut *tx)
        .await?;
    super::controls::resume(&mut tx, now).await?;
    let due = sqlx::query_as::<_, (Uuid, String)>(concat!(
        "SELECT a.id,a.owner FROM mira_automations a
         JOIN mira_runtime_status s ON s.id=1 AND s.ready AND ",
        fresh_heartbeat!("s.heartbeat_at"),
        "
         LEFT JOIN mira_agents g ON g.owner=a.owner AND g.id::text=a.settings->>'agent'
         WHERE a.deleted_at IS NULL AND a.next_run_at<=$1 AND ",
        automation_ready!("NULL::jsonb"),
        " ORDER BY a.next_run_at,a.id LIMIT 20"
    ))
    .bind(now)
    .fetch_all(&mut *tx)
    .await?;
    for owner in due.iter().map(|(_, o)| o).collect::<BTreeSet<_>>() {
        controls(&mut tx, owner).await?
    }
    let ids: Vec<_> = due.into_iter().map(|(id, _)| id).collect();
    let rows=sqlx::query("SELECT a.id,a.owner,a.schedule,a.next_run_at,
        EXISTS(SELECT 1 FROM mira_switches s WHERE s.owner=a.owner AND s.key='automation:'||a.id::text AND s.enabled)
        AND NOT EXISTS(SELECT 1 FROM mira_switches s WHERE s.owner=a.owner AND s.key='autonomy' AND NOT s.enabled)
        AND (a.kind<>'memory' OR a.settings->>'useMemory' IS DISTINCT FROM 'false')
        AND (a.schedule->>'event' IS DISTINCT FROM 'agentmail' OR EXISTS(SELECT 1 FROM mira_switches s WHERE s.owner=a.owner AND s.key='integration:agentmail' AND s.enabled)) AS allowed,
        EXISTS(SELECT 1 FROM mira_runs r WHERE r.owner=a.owner AND r.automation_id=a.id AND r.state IN ('queued','running')) AS active
        FROM mira_automations a WHERE a.id=ANY($1) AND a.deleted_at IS NULL AND a.next_run_at<=$2 ORDER BY a.next_run_at,a.id FOR UPDATE SKIP LOCKED").bind(ids).bind(now).fetch_all(&mut *tx).await?;
    let mut queued = 0;
    for r in rows {
        let id: Uuid = r.get("id");
        let owner: String = r.get("owner");
        let allowed = r.get::<bool, _>("allowed");
        let s: MiraSchedule = serde_json::from_value(r.get("schedule"))?;
        let next = s.next(now, r.get("next_run_at"))?;
        if !s.once() || !allowed {
            sqlx::query("UPDATE mira_automations SET next_run_at=$2 WHERE id=$1")
                .bind(id)
                .bind(next)
                .execute(&mut *tx)
                .await?;
        }
        if !allowed
            || r.get::<bool, _>("active")
            || !turns::queue_space(&mut tx, &owner, false).await?
        {
            continue;
        }
        launch(&mut tx, &owner, "mira:scheduler", id, Uuid::now_v7(), None).await?;
        if s.once() {
            sqlx::query("UPDATE mira_automations SET next_run_at=NULL WHERE id=$1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        queued += 1;
    }
    queued += super::continuations::dispatch(&mut tx, now).await?;
    super::events::observe(&mut tx, now).await?;
    let signals = super::signals::poll(pool, &mut tx, now).await?;
    queued += super::events::dispatch(&mut tx, now, &signals).await?;
    tx.commit().await?;
    Ok(queued)
}
