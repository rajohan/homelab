//! Install a paused set once. Older teams can explicitly add missing defaults.
use super::*;
use flows::Kind::{Review, Work};
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct Preset {
    lead: Option<String>,
    route: Option<String>,
    #[serde(flatten)]
    definition: Definition,
}

pub(super) async fn available(
    db: &mut sqlx::PgConnection,
    owner: &str,
) -> Result<bool, Error> {
    Ok(sqlx::query_scalar("SELECT NOT EXISTS(SELECT FROM mira_audit WHERE owner=$1
        AND actor='system:agents' AND action='presets.installed' AND target='specialist-schedules')")
        .bind(owner).fetch_one(db).await?)
}

pub(super) async fn add(pool: &PgPool, owner: &str) -> Result<output::Presets, Error> {
    let mut tx = pool.begin().await?;
    controls(&mut tx, owner).await?;
    flows::lock(&mut tx, owner).await?;
    if !available(&mut tx, owner).await? {
        return Ok(output::Presets::default());
    }
    let team = agents::extend_team(&mut tx, owner, false).await?;
    let added = install(&mut tx, owner, &team).await?;
    tx.commit().await?;
    Ok(added)
}

/// Called while holding both locks. Only schedules created here can inherit
/// the new flows. Existing schedules retain their switches, grants and pins.
pub(in crate::mira) async fn install(
    tx: &mut Tx<'_>,
    owner: &str,
    team: &BTreeMap<&str, Uuid>,
) -> Result<output::Presets, Error> {
    let mut added = output::Presets::default();
    let mut routes = BTreeMap::new();
    for (name, steps) in [
        (
            "Daily briefing",
            &[
                (
                    "Monitor",
                    Work,
                    "Check current operations, backups and alerts for the requested period. Pass along dated evidence, gaps and intentional pauses.",
                ),
                (
                    "Planner",
                    Work,
                    "Combine Monitor's evidence with current tasks, calendar commitments and decisions. Pass on the verified facts, priorities and gaps needed for the requested report.",
                ),
                (
                    "Writer",
                    Work,
                    "Write the requested brief or summary in the operator's language. Keep verified facts, decisions, dates and meaningful gaps. Return the draft to the lead for final checks and delivery.",
                ),
            ][..],
        ),
        (
            "Code improvement",
            &[
                (
                    "Planner",
                    Work,
                    "Choose at most one worthwhile change. State the evidence, scope, acceptance criteria and checks. Return no change when no work is justified.",
                ),
                (
                    "Coder",
                    Work,
                    "Check the plan against the current repository. Return the exact proposed edits, rationale and checks for the lead. Leave submission to the lead.",
                ),
                (
                    "Reviewer",
                    Review,
                    "Review the proposed edits for correctness and safety. When the checked diff is provided, inspect the actual change and reject any discrepancy.",
                ),
                (
                    "QA",
                    Review,
                    "Assess the proposal against its acceptance criteria and required checks. When the checked diff is provided, verify it against the check results and flag missing evidence.",
                ),
            ][..],
        ),
    ] {
        if let Some(pin) = flows::starter(tx, owner, team, name, steps).await? {
            routes.insert(name, pin);
            added.flows += 1;
        } else {
            added.unavailable.push(name.into());
        }
    }
    let presets: Vec<Preset> = serde_json::from_str(include_str!("presets.json"))?;
    let now = Utc::now();
    for Preset {
        lead,
        route,
        definition: mut d,
    } in presets
    {
        d.schedule.for_kind(&d.kind)?;
        let schedule = json!(d.schedule);
        // Include retired schedules. A rename or a changed prompt must not
        // create another listener for the same event or a duplicate timer.
        if sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM mira_automations
            WHERE owner=$1 AND (lower(title)=lower($2) OR schedule->>'event'=$3::jsonb->>'event'
                OR (kind=$4 AND (schedule=$3 OR prompt=$5))))")
            .bind(owner).bind(&d.title).bind(&schedule).bind(d.kind.value()).bind(&d.prompt)
            .fetch_one(&mut **tx).await? {
            continue;
        }
        let mut settings = defaults();
        if let Some(lead) = lead {
            let Some(agent) = team.get(lead.as_str()) else {
                added.unavailable.push(d.title);
                continue;
            };
            settings["agent"] = json!(agent);
        }
        if let Some(route) = route {
            let Some(&pin) = routes.get(route.as_str()) else {
                added.unavailable.push(d.title);
                continue;
            };
            d.flow = Some(pin);
        }
        let id = Uuid::now_v7();
        insert(
            tx,
            owner,
            id,
            &d,
            d.schedule.next(now, now)?,
            settings,
            "Review the schedule and integrations before enabling.",
        )
        .await?;
        crate::event_as(
            tx,
            owner,
            "system:agents",
            "automation.created",
            &id.to_string(),
        )
        .await?;
        added.created += 1;
    }
    crate::event_as(
        tx,
        owner,
        "system:agents",
        "presets.installed",
        "specialist-schedules",
    )
    .await?;
    Ok(added)
}
