//! Account for the operator's retained runs without reading prompts or replies.
use crate::Error;
use chrono::{Duration, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, types::Json};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Window {
    period: Period,
}

#[derive(Deserialize, JsonSchema)]
enum Period {
    #[serde(rename = "7d")]
    Week,
    #[serde(rename = "30d")]
    Month,
    #[serde(rename = "90d")]
    Quarter,
}

#[derive(Default, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Counts {
    runs: i64,
    reported: i64,
    tokens: Option<i64>,
    finished: i64,
    seconds: i64,
}

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Group {
    name: String,
    provider: Option<String>,
    counts: Counts,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::mira) struct History {
    since: String,
    totals: Counts,
    /// Consecutive 24-hour intervals from since, grouped by start time.
    days: Vec<Counts>,
    agents: Vec<Group>,
    models: Vec<Group>,
    more_agents: bool,
    more_models: bool,
}

// Keep daily totals and coverage independent of the number of distinct models
// or past specialists. The same run can occur once in each breakdown.
pub(super) async fn read(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    let Window { period } = serde_json::from_value(input)?;
    let days = match period {
        Period::Week => 7,
        Period::Month => 30,
        Period::Quarter => 90,
    };
    let until = Utc::now();
    let since = until - Duration::days(days);
    let mut result = History {
        since: since.to_rfc3339(),
        totals: Counts::default(),
        days: vec![Counts::default(); days as usize],
        agents: vec![],
        models: vec![],
        more_agents: false,
        more_models: false,
    };
    let rows = sqlx::query_as::<_,(Option<i32>,Option<String>,Option<String>,Option<String>,Json<Counts>)>(
        concat!(r#"WITH measured AS (
        SELECT floor(extract(epoch FROM r.started_at - $2::timestamptz)/86400)::int AS day,
            "#,crate::mira::run_agent_name!(),r#",
            coalesce(r.effective_settings->>'model','Unknown') AS model,
            r.effective_settings->>'provider' AS provider,
            CASE WHEN r.usage->>'model'=r.effective_settings->>'model'
                   AND r.usage->>'provider'=r.effective_settings->>'provider'
                THEN (r.usage->>'reportedTokens')::bigint END AS tokens,
            CASE WHEN r.finished_at BETWEEN r.started_at AND $3
                THEN extract(epoch FROM r.finished_at-r.started_at) END AS seconds
        FROM mira_runs r
        LEFT JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner AND c.deleted_at IS NULL
        WHERE r.owner=$1 AND r.started_at >= $2 AND r.started_at < $3
    ), counts AS (
        SELECT day, CASE WHEN grouping(agent)=0 THEN coalesce(agent,'Deleted conversation') END AS agent,
            model,provider, count(*) AS runs, count(tokens) AS reported, sum(tokens)::bigint AS tokens,
            count(seconds) AS finished, coalesce(sum(seconds),0)::bigint AS seconds,
            row_number() OVER(PARTITION BY grouping(day,agent,model)
                ORDER BY count(*) DESC, sum(tokens) DESC NULLS LAST,day,agent,model,provider) AS position
        FROM measured
        GROUP BY GROUPING SETS((),(day),(agent),(model,provider))
    )
    SELECT day,agent,model,provider,jsonb_build_object(
        'runs',runs,'reported',reported,'tokens',tokens,'finished',finished,'seconds',seconds)
    FROM counts WHERE day IS NOT NULL OR position <= 51 ORDER BY position"#)
    ).bind(owner).bind(since).bind(until).fetch_all(pool).await?;
    for (day, agent, model, provider, Json(counts)) in rows {
        if let Some(day) = day {
            result.days[day as usize] = counts;
        } else if let Some(name) = agent {
            result.agents.push(Group {
                name,
                provider: None,
                counts,
            });
        } else if let Some(name) = model {
            result.models.push(Group {
                name,
                provider,
                counts,
            });
        } else {
            result.totals = counts;
        }
    }
    result.more_agents = result.agents.len() > 50;
    result.more_models = result.models.len() > 50;
    result.agents.truncate(50);
    result.models.truncate(50);
    Ok(json!(result))
}
