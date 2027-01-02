//! Read setup through its ordinary domain operations. Changes require a
//! one-use operator decision and retain each record's version checks.
use super::{
    Control, Error, PgPool, ResultKind, RunPrincipal, Uuid, Value, control, denied, json,
};
use crate::mira::{agents, automations, channels, flows};

pub(super) const READS: &[(&str, &str)] = &[
    ("mira_automations_list", "mira:schedules:read"),
    ("mira_automations_preview", "mira:schedules:read"),
    ("mira_agents_list", "mira:team:read"),
    ("mira_agents_read", "mira:team:read"),
    ("mira_flows_list", "mira:team:read"),
    ("mira_channels_list", "mira:team:read"),
];

pub(super) const CONTROLS: &[Control] = &[
    control(
        "mira_automations_create",
        "mira:schedules:edit",
        &["mira:schedules:read"],
        "mira_automations_list",
        ResultKind::Record,
    ),
    control(
        "mira_automations_update",
        "mira:schedules:edit",
        &["mira:schedules:read"],
        "mira_automations_list",
        ResultKind::Record,
    ),
    control(
        "mira_automations_delete",
        "mira:schedules:delete",
        &["mira:schedules:read"],
        "mira_automations_list",
        ResultKind::Saved,
    ),
    control(
        "mira_automations_run",
        "mira:schedules:run",
        &["mira:schedules:read"],
        "mira_automations_list",
        ResultKind::StartedRun,
    ),
    control(
        "mira_controls_set",
        "mira:schedules:switch",
        &["mira:schedules:read"],
        "mira_controls_list",
        ResultKind::Saved,
    ),
    control(
        "mira_automations_presets",
        "mira:schedules:edit",
        &[
            "mira:schedules:read",
            "mira:team:read",
            "mira:team:profiles",
            "mira:team:flows",
        ],
        "mira_automations_list",
        ResultKind::Saved,
    ),
    control(
        "mira_agents_save",
        "mira:team:profiles",
        &["mira:team:read"],
        "mira_agents_list",
        ResultKind::Record,
    ),
    control(
        "mira_agents_delete",
        "mira:team:delete",
        &["mira:team:read"],
        "mira_agents_list",
        ResultKind::Saved,
    ),
    control(
        "mira_flows_save",
        "mira:team:flows",
        &["mira:team:read"],
        "mira_flows_list",
        ResultKind::Record,
    ),
    control(
        "mira_flows_delete",
        "mira:team:delete",
        &["mira:team:read"],
        "mira_flows_list",
        ResultKind::Saved,
    ),
    control(
        "mira_channels_save",
        "mira:team:channels",
        &["mira:team:read"],
        "mira_channels_list",
        ResultKind::Record,
    ),
    control(
        "mira_channels_delete",
        "mira:team:delete",
        &["mira:team:read"],
        "mira_channels_list",
        ResultKind::Saved,
    ),
];

fn changed() -> Error {
    Error::conflict(
        "This record changed. Check the latest version and its current settings.",
    )
}

async fn schedule(
    pool: &PgPool,
    run: &RunPrincipal,
    name: &str,
    args: &Value,
) -> Result<Value, Error> {
    let edit = matches!(name, "mira_automations_create" | "mira_automations_update");
    if edit && args["mailScope"].is_null() {
        return Err(Error::bad(
            "Include mailScope in the reviewed schedule. Use none for work without mail.",
        ));
    }
    let inventory = run.allows("ops_infrastructure_inventory");
    if !inventory && !args["maintenance"].is_null() {
        return Err(denied());
    }
    if name == "mira_automations_create" {
        return Ok(json!({"startsPaused":true}));
    }
    let switch = name == "mira_controls_set";
    let id = if switch {
        if !args["inboxId"].is_null() {
            return Err(denied());
        }
        automations::controls::schedule_key(args["key"].as_str().ok_or_else(denied)?)?
    } else {
        serde_json::from_value(args["id"].clone())?
    };
    let version = serde_json::from_value::<i32>(args["version"].clone())?;
    let activate = name == "mira_automations_run" || switch && args["enabled"] == true;
    // The switch tracks pause/resume, the definition tracks what will run.
    // Show the saved instructions on activation even when the only input
    // from the assistant is a switch key. Never silently drop a hidden scope.
    let target = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_strip_nulls(jsonb_build_object(
             'schedule',a.title,'scheduleVersion',a.version,
             'currentMailAccess',CASE WHEN $5 OR $6 THEN a.mail_scope END,
             'instructions',CASE WHEN $5 THEN a.prompt END,
             'trigger',CASE WHEN $5 THEN a.schedule END,
             'flowVersion',CASE WHEN $5 THEN a.flow END,
             'maintenanceScope',CASE WHEN $5 THEN a.maintenance END))
         FROM mira_automations a JOIN mira_switches s
           ON s.owner=a.owner AND s.key='automation:'||a.id::text
         WHERE a.owner=$1 AND a.id=$2 AND a.deleted_at IS NULL
           AND CASE WHEN $3 THEN s.version ELSE a.version END=$4
           AND ($7 OR a.maintenance IS NULL OR NOT ($5 OR $6))",
    )
    .bind(run.owner())
    .bind(id)
    .bind(switch)
    .bind(version)
    .bind(activate)
    .bind(edit)
    .bind(inventory)
    .fetch_optional(pool)
    .await?
    .ok_or_else(changed)?;
    Ok(target)
}

// Show the saved target even when the proposed change renames it. The model
// supplies identifiers, never the names used to identify an existing record.
pub(super) async fn describe(
    pool: &PgPool,
    run: &RunPrincipal,
    name: &str,
    evidence: &mut Value,
) -> Result<(), Error> {
    let args = &evidence["arguments"]["arguments"];
    let owner = run.owner();
    if matches!(
        name,
        "mira_automations_create"
            | "mira_automations_run"
            | "mira_automations_delete"
            | "mira_automations_update"
            | "mira_controls_set"
    ) {
        evidence["target"] = schedule(pool, run, name, args).await?;
        return Ok(());
    }
    let query = match name {
        "mira_agents_save" | "mira_agents_delete" => {
            "SELECT name FROM mira_agents WHERE owner=$1 AND id=$2 AND version=$3"
        }
        "mira_flows_save" | "mira_flows_delete" => {
            "SELECT name FROM mira_flows WHERE owner=$1 AND id=$2 AND version=$3"
        }
        "mira_channels_save" | "mira_channels_delete" => {
            "SELECT name FROM mira_channels WHERE owner=$1 AND id=$2 AND version=$3"
        }
        _ => return Ok(()),
    };
    let id: Option<Uuid> = serde_json::from_value(args["id"].clone())?;
    let version: Option<i32> = serde_json::from_value(args["version"].clone())?;
    if name == "mira_agents_save" {
        let grants = sqlx::query_as::<_,(bool,bool)>("SELECT may_change,may_edit_code FROM mira_agents WHERE owner=$1 AND id=$2 AND version=$3")
            .bind(owner).bind(id).bind(version).fetch_optional(pool).await?.unwrap_or_default();
        if grants != (args["changes"] == true, args["code"] == true) {
            return Err(Error::forbidden(
                "Keep the specialist’s current Changes and Code edits settings. Only the operator can change them in the profile editor.",
            ));
        }
    }
    if name.ends_with("_save") && id.is_none() && version.is_none() {
        return Ok(());
    }
    let title = sqlx::query_scalar::<_, String>(query)
        .bind(owner)
        .bind(id)
        .bind(version)
        .fetch_optional(pool)
        .await?
        .ok_or_else(changed)?;
    evidence["target"] = json!({"currentName":title});
    Ok(())
}

pub(super) async fn execute(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
    version: Option<i32>,
) -> Result<Value, Error> {
    match op {
        "mira_controls_set" => {
            automations::controls::reviewed_schedule(
                pool,
                owner,
                input,
                version.ok_or_else(denied)?,
            )
            .await
        }
        "mira_automations_create"
        | "mira_automations_update"
        | "mira_automations_run"
        | "mira_automations_delete"
        | "mira_automations_presets" => automations::call(pool, owner, op, input).await,
        "mira_agents_save" | "mira_agents_delete" => {
            agents::call(pool, owner, op, input).await
        }
        "mira_flows_save" | "mira_flows_delete" => {
            flows::call(pool, owner, op, input).await
        }
        "mira_channels_save" | "mira_channels_delete" => {
            channels::call(pool, owner, op, input).await
        }
        _ => Err(denied()),
    }
}
