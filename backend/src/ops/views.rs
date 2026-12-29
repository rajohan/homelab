//! Operator bookmarks. The saved fields are data, never a query, URL or command.
use super::page::Sort;
use crate::Error;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, types::Json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

const SECTIONS: &[&str] = &[
    "changes",
    "hosts",
    "pools",
    "drives",
    "applications",
    "checks",
    "incidents",
    "resolved",
    "rules",
    "security",
    "backups",
    "schedules",
    "jobs",
    "queue",
    "agentRuns",
    "automationRuns",
    "automations",
    "profiles",
    "updates",
    "software",
    "configuration",
    "restarts",
    "dependencies",
    "tasks",
    "reports",
    "files",
    "logs",
    "mail",
];

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct View {
    name: String,
    search: String,
    filters: BTreeMap<String, String>,
    sort: Option<Sort>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Target {
    section: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Save {
    section: String,
    revision: Option<Uuid>,
    views: Vec<View>,
}

#[derive(Serialize, JsonSchema, Default)]
pub(super) struct SavedViews {
    revision: Option<Uuid>,
    views: Vec<View>,
}

pub(super) fn schema(write: bool) -> Value {
    let mut schema = if write {
        json!(schemars::schema_for!(Save))
    } else {
        json!(schemars::schema_for!(Target))
    };
    schema["properties"]["section"]["enum"] = json!(SECTIONS);
    schema
}

fn check_section(section: &str) -> Result<(), Error> {
    if !SECTIONS.contains(&section) {
        return Err(Error::bad("Unknown saved view section."));
    }
    Ok(())
}

fn short(value: &str, limit: usize) -> bool {
    value.encode_utf16().count() <= limit && !value.chars().any(char::is_control)
}

fn validate(views: &[View]) -> Result<(), Error> {
    if views.len() > 16 {
        return Err(Error::bad("Keep up to 16 saved views per list."));
    }
    let mut names = BTreeSet::new();
    for view in views {
        if view.name.trim() != view.name
            || view.name.is_empty()
            || !short(&view.name, 48)
            || !names.insert(view.name.to_lowercase())
        {
            return Err(Error::bad("Use a unique view name of up to 48 characters."));
        }
        if !short(&view.search, 256)
            || view.filters.len() > 8
            || view.filters.iter().any(|(key, value)| {
                key.is_empty()
                    || key.len() > 24
                    || !key.bytes().all(|c| c.is_ascii_alphabetic())
                    || !short(value, 160)
            })
            || view
                .sort
                .as_ref()
                .is_some_and(|sort| sort.id.is_empty() || !short(&sort.id, 80))
        {
            return Err(Error::bad("Invalid saved filters or order."));
        }
    }
    // Leave space for the whitespace that PostgreSQL adds to the text form.
    if serde_json::to_vec(views)?.len() > 30_000 {
        return Err(Error::bad(
            "Saved views are too large. Shorten a search or remove a view.",
        ));
    }
    Ok(())
}

pub(super) async fn read(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    let Target { section } = serde_json::from_value(input)?;
    check_section(&section)?;
    let row = sqlx::query_as::<_, (Uuid, Json<Vec<View>>)>(
        "SELECT revision,views FROM dashboard_saved_views WHERE owner=$1 AND section=$2",
    )
    .bind(owner)
    .bind(section)
    .fetch_optional(pool)
    .await?;
    Ok(json!(match row {
        Some((revision, Json(views))) => SavedViews {
            revision: Some(revision),
            views
        },
        None => SavedViews::default(),
    }))
}

pub(super) async fn save(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    let Save {
        section,
        revision,
        views,
    } = serde_json::from_value(input)?;
    check_section(&section)?;
    validate(&views)?;
    // A fresh random revision prevents a stale editor overwriting a list
    // that another device has deleted and re-created.
    let next = Uuid::now_v7();
    let saved = match revision {
        Some(old) if views.is_empty() => {
            sqlx::query(
                "DELETE FROM dashboard_saved_views WHERE owner=$1 AND section=$2 AND revision=$3",
            )
            .bind(owner)
            .bind(&section)
            .bind(old)
            .execute(pool)
            .await?
        }
        Some(old) => {
            sqlx::query(
                "UPDATE dashboard_saved_views SET revision=$4,views=$5
                 WHERE owner=$1 AND section=$2 AND revision=$3",
            )
            .bind(owner)
            .bind(&section)
            .bind(old)
            .bind(next)
            .bind(Json(&views))
            .execute(pool)
            .await?
        }
        None if views.is_empty() => return Err(Error::bad("Choose a view to save.")),
        None => {
            sqlx::query(
                "INSERT INTO dashboard_saved_views (owner,section,revision,views)
                 VALUES ($1,$2,$3,$4) ON CONFLICT (owner,section) DO NOTHING",
            )
            .bind(owner)
            .bind(&section)
            .bind(next)
            .bind(Json(&views))
            .execute(pool)
            .await?
        }
    };
    if saved.rows_affected() != 1 {
        return Err(Error::conflict(
            "Saved views changed on another device. Reopen the list before editing.",
        ));
    }
    Ok(json!(SavedViews {
        revision: (!views.is_empty()).then_some(next),
        views
    }))
}
