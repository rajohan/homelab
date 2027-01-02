use super::*;
use crate::ops::page::{self, Cursor, Direction, Field, Kind as FieldKind, Sort};

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum View {
    Timed,
    Events,
    Paused,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct List {
    /// Inspect one current definition even when it has moved past the loaded pages.
    id: Option<Uuid>,
    /// Timed and event schedules include paused definitions. Omit for all.
    view: Option<View>,
    /// Search the name, instructions, trigger and (with agent access) assigned specialist.
    #[serde(default)]
    #[schemars(length(max = 160))]
    search: String,
    /// next (earliest enabled occurrence first), title or trigger.
    sort: Option<Sort>,
    cursor: Option<Cursor>,
}

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Counts {
    all: i64,
    events: i64,
    paused: i64,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::mira) struct Schedules {
    rows: Vec<Automation>,
    next_cursor: Option<Cursor>,
    /// Whole collection before filters, only on the first page of a list without an ID.
    #[serde(skip_serializing_if = "Option::is_none")]
    counts: Option<Counts>,
    /// Existing operators can opt in once. No effect on live jobs.
    #[serde(skip_serializing_if = "Option::is_none")]
    defaults_available: Option<bool>,
}

const FROM: &str = " FROM mira_automations a
    LEFT JOIN mira_switches s ON s.owner=a.owner AND s.key='automation:'||a.id::text
    WHERE a.deleted_at IS NULL AND a.owner=";

pub(super) async fn list(pool: &PgPool, owner: &str, req: List) -> Result<Value, Error> {
    let search = bounded(&req.search, 0, 160)?;
    let sort = req.sort.unwrap_or_else(|| Sort {
        id: "next".into(),
        direction: Direction::Ascending,
    });
    let (key, kind) = match sort.id.as_str() {
        "next" => ("sort_time", FieldKind::Timestamp),
        "title" => ("lower(title)", FieldKind::Text),
        "trigger" => ("(schedule->>'kind')", FieldKind::Text),
        _ => return Err(Error::bad("Unknown automation sort column.")),
    };
    let field = Field {
        sql: key,
        kind,
        nullable: sort.id == "next",
    };
    // Only the scheduler determines the next instant. A disabled definition can
    // retain a timestamp, but should sort alongside other non-scheduled work.
    let mut query = page::query();
    query
        .push("plans.*,")
        .push(key)
        .push(
            r#" AS __key FROM (
        SELECT a.id,a.title,a.prompt,a.kind,a.delivery,a.schedule,a.flow,a.settings,a.mail_scope AS "mailScope",
            CASE WHEN "#,
        )
        .push_bind(crate::calendar::can_read_automatic())
        .push(
            r#" THEN a.maintenance END AS maintenance,
            a.fallback_models AS "fallbackModels",a.budget_seconds AS "budgetSeconds",
            a.version,a.next_run_at AS "nextRunAt",
            CASE WHEN s.enabled THEN a.next_run_at END AS sort_time"#,
        )
        .push(FROM)
        .push_bind(owner);
    if let Some(id) = req.id {
        query.push(" AND a.id=").push_bind(id);
    }
    match req.view {
        Some(View::Timed) => query.push(" AND a.schedule->>'kind'<>'event'"),
        Some(View::Events) => query.push(" AND a.schedule->>'kind'='event'"),
        Some(View::Paused) => query.push(" AND NOT s.enabled"),
        None => &mut query,
    };
    if !search.is_empty() {
        query.push(" AND strpos(lower(concat_ws(' ',a.title,a.prompt,a.schedule->>'kind',
            replace(a.schedule->>'event','_',' '),a.schedule->>'expression',a.schedule->>'time'");
        if crate::has_grant("mira:agents:read") {
            query.push(",CASE WHEN a.settings->>'agent' IS NULL THEN 'Mira' ELSE
                (SELECT g.name FROM mira_agents g WHERE g.owner=a.owner AND g.id::text=a.settings->>'agent') END");
        }
        query.push(")),lower(").push_bind(search).push("))>0");
    }
    query.push(") plans WHERE true");
    // Keep the first page and totals on one snapshot, even if a pause is
    // accepted while this request is running.
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let counts = if req.id.is_none() && req.cursor.is_none() {
        let (all, events, paused) = sqlx::QueryBuilder::new(
            "SELECT count(*),count(*) FILTER (WHERE a.schedule->>'kind'='event'),
            count(*) FILTER (WHERE NOT s.enabled)",
        )
        .push(FROM)
        .push_bind(owner)
        .build_query_as()
        .fetch_one(&mut *tx)
        .await?;
        Some(Counts {
            all,
            events,
            paused,
        })
    } else {
        None
    };
    let defaults_available = if counts.is_some() && !crate::is_external() {
        Some(presets::available(&mut tx, owner).await?)
    } else {
        None
    };
    let (rows, next_cursor) =
        page::fetch(&mut *tx, query, field, sort, req.cursor.as_ref(), 30).await?;
    tx.commit().await?;
    Ok(json!(Schedules {
        rows,
        next_cursor,
        counts,
        defaults_available
    }))
}
