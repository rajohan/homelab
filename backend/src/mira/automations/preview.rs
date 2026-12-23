//! Evaluate a schedule and synthetic input. No delivery, worker or model is started.
use super::{
    schedule::{Event, MiraSchedule, Trigger},
    *,
};
use chrono::Duration;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Preview {
    schedule: MiraSchedule,
    flow: Option<Versioned>,
    saved: Option<Versioned>,
    /// An unsaved interval has no database anchor. Keep its first preview
    /// fixed while trying different simulated instants.
    anchor: Option<DateTime<Utc>>,
    sample: Option<Sample>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Sample {
    Clock {
        at: DateTime<Utc>,
    },
    Event {
        event: Event,
        observation: Option<conditions::Probe>,
    },
}

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(in crate::mira) struct Forecast {
    upcoming: Vec<DateTime<Utc>>,
    blockers: Vec<&'static str>,
    outcome: Option<Outcome>,
}

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Outcome {
    pub matched: bool,
    pub reason: &'static str,
    pub eligible_at: Option<DateTime<Utc>>,
}

impl Outcome {
    pub(super) fn skipped(reason: &'static str) -> Self {
        Self {
            matched: false,
            reason,
            eligible_at: None,
        }
    }
    pub(super) fn matches(reason: &'static str, at: DateTime<Utc>) -> Self {
        Self {
            matched: true,
            reason,
            eligible_at: Some(at),
        }
    }
}

fn simulate(
    schedule: &MiraSchedule,
    sample: Sample,
    now: DateTime<Utc>,
    anchor: DateTime<Utc>,
) -> Result<Outcome, Error> {
    match (schedule, sample) {
        (
            MiraSchedule::Trigger(Trigger::Event { event, conditions }),
            Sample::Event {
                event: source,
                observation,
            },
        ) => {
            if source != *event {
                return Ok(Outcome::skipped(
                    "This event belongs to a different trigger.",
                ));
            }
            if let Some(rule) = conditions {
                return rule.probe(
                    source,
                    observation
                        .ok_or_else(|| Error::bad("Provide a sample observation."))?,
                    now,
                );
            }
            let reason = match source {
                Event::Agentmail => {
                    "A newly received message from the configured inbox matches."
                }
                Event::TaskDue => "The open sample task has reached its due time.",
                Event::DocumentationApproved => {
                    "The operator approved this verified Knowledge edit for a draft pull request."
                }
                Event::CloudflareChanged => {
                    "Both Cloudflare publications agree on a change to the Edge ranges."
                }
                Event::TaskChanged => {
                    "An operator edited the sample task and no work is running."
                }
                Event::ChatIdle => {
                    "The shared sample conversation has enough new messages and has gone quiet."
                }
                _ => return Err(Error::bad("Missing observation conditions.")),
            };
            Ok(Outcome::matches(reason, now))
        }
        (MiraSchedule::Trigger(Trigger::Event { .. }), _) | (_, Sample::Event { .. }) => {
            Ok(Outcome::skipped("The sample and trigger types differ."))
        }
        (_, Sample::Clock { at }) => {
            let end = now
                .checked_add_signed(Duration::days(3660))
                .ok_or_else(|| Error::bad("Invalid preview period."))?;
            if at <= now || at > end {
                return Ok(Outcome::skipped("Use a future time within ten years."));
            }
            let prior = at - Duration::milliseconds(1);
            Ok(if schedule.next(prior, anchor)? == Some(at) {
                Outcome::matches("This instant is a scheduled occurrence.", at)
            } else {
                Outcome::skipped("This instant falls outside the schedule.")
            })
        }
    }
}

pub(super) async fn forecast(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    let Preview {
        schedule,
        flow,
        saved,
        anchor: proposed,
        sample,
    } = serde_json::from_value(input)?;
    let now = Utc::now();
    let mut anchor = proposed.unwrap_or(now);
    if anchor < now - Duration::days(31) || anchor > now + Duration::minutes(5) {
        return Err(Error::bad(
            "Refresh the preview to use a current starting point.",
        ));
    }
    let mut blockers = vec![];
    if let Some(pin)=flow && !sqlx::query_scalar::<_,bool>(
        "SELECT EXISTS(SELECT FROM mira_flows WHERE owner=$1 AND id=$2 AND version=$3)")
        .bind(owner).bind(pin.id).bind(pin.version).fetch_one(pool).await?{
        blockers.push("The selected flow changed. Review and select it again.");
    }
    if let MiraSchedule::Trigger(Trigger::Event { event, conditions }) = &schedule {
        event.validate(conditions.as_ref())?;
    }
    if let Some(Versioned { id, version }) = saved {
        let row=sqlx::query(concat!("SELECT a.schedule,a.flow,a.next_run_at,
      a.kind='memory' AND a.settings->>'useMemory' IS NOT DISTINCT FROM 'false' AS memory_off,
      EXISTS(SELECT FROM mira_switches w WHERE w.owner=a.owner AND w.key='automation:'||a.id::text AND w.enabled) AS enabled,
      NOT EXISTS(SELECT FROM mira_switches w WHERE w.owner=a.owner AND w.key='autonomy' AND NOT w.enabled) AS autonomous,
      EXISTS(SELECT FROM mira_switches w WHERE w.owner=a.owner AND w.key='integration:agentmail' AND w.enabled) AS mail,
      a.kind='improvement' AS coding,
      EXISTS(SELECT FROM mira_runs r WHERE r.owner=a.owner AND r.automation_id=a.id AND r.state IN ('queued','running')) AS busy,
      COALESCE(s.ready AND ",fresh_heartbeat!("s.heartbeat_at")," AND ",automation_ready!("NULL::jsonb"),",false) AS ready
      FROM mira_automations a LEFT JOIN mira_agents g ON g.owner=a.owner AND g.id::text=a.settings->>'agent'
      LEFT JOIN mira_runtime_status s ON s.id=1
      WHERE a.owner=$1 AND a.id=$2 AND a.version=$3 AND a.deleted_at IS NULL"))
   .bind(owner).bind(id).bind(version).fetch_optional(pool).await?
   .ok_or_else(||Error::conflict("This automation changed. Refresh it before previewing."))?;
        if row.get::<Value, _>("schedule") != json!(schedule)
            || row
                .try_get::<Option<Json<Versioned>>, _>("flow")?
                .map(|p| p.0)
                != flow
        {
            return Err(Error::conflict(
                "Preview the edited schedule before saving.",
            ));
        }
        anchor = row
            .get::<Option<DateTime<Utc>>, _>("next_run_at")
            .unwrap_or(now);
        if !row.get::<bool, _>("enabled") {
            blockers.push("This automation is paused.");
        }
        if !row.get::<bool, _>("autonomous") {
            blockers.push("Automatic work is paused.");
        }
        if row.get::<bool, _>("busy") {
            blockers.push("A run is already queued or in progress.");
        }
        if matches!(
            &schedule,
            MiraSchedule::Trigger(Trigger::Event {
                conditions: Some(_),
                ..
            })
        ) && signals::blocked(pool, id).await?
        {
            blockers.push("The executor lacks the required dashboard read access.");
        }
        if row.get::<bool, _>("memory_off") {
            blockers.push("Saved memory is disabled.");
        }
        if row.get::<bool, _>("coding")
            && !super::super::improvements::ready(&mut *pool.acquire().await?, owner, id)
                .await?
        {
            blockers.push("Review Code permissions and the Main and GitHub connections.");
        }
        if !row.get::<bool, _>("ready") {
            blockers.push("No ready executor and connected model are available.");
        }
        if matches!(
            schedule,
            MiraSchedule::Trigger(Trigger::Event {
                event: Event::Agentmail,
                ..
            })
        ) {
            if !row.get::<bool, _>("mail") {
                blockers.push("Mail is paused.");
            } else if !sqlx::query_scalar::<_, bool>(events::MAIL_CURRENT)
                .bind(owner)
                .fetch_one(pool)
                .await?
            {
                blockers.push("The configured inbox is offline.");
            }
        }
    }
    let mut upcoming = Vec::with_capacity(3);
    let mut after = now;
    for _ in 0..3 {
        let Some(next) = schedule.next(after, anchor)? else {
            break;
        };
        if next <= after {
            return Err(Error::bad("The schedule did not advance."));
        }
        upcoming.push(next);
        after = next;
    }
    let outcome = sample
        .map(|s| simulate(&schedule, s, now, anchor))
        .transpose()?;
    Ok(json!(Forecast {
        upcoming,
        blockers,
        outcome
    }))
}
