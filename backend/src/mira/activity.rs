mod output;
pub(super) use output::output_schema;
use sqlx::types::Json;
pub(in crate::mira) mod evidence;
pub(in crate::mira) mod record;
use super::*;

const READ: &str = "mira:activity:read";
pub(super) const OPS: &[Operation] = &[
    Operation::new::<Timeline>(
        "mira_activity_list",
        "Read work notes and tool receipts in an owned run.",
        READ,
    ),
    Operation::new::<Command>(
        "mira_activity_output",
        "Read stored command output for a specific manual run receipt.",
        READ,
    ),
    Operation::new::<Agents>(
        "mira_activity_subagents",
        "List child agents in one conversation.",
        READ,
    ),
    Operation::new::<Agent>(
        "mira_activity_subagent",
        "Read a child agent's assignment, model, state and messages.",
        READ,
    ),
];
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Tools,
    Notes,
    Timeline,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Timeline {
    id: Uuid,
    kind: Kind,
    agent_thread_id: Option<Uuid>,
    before: Option<Uuid>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Command {
    id: Uuid,
    receipt_id: Uuid,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Agents {
    id: Uuid,
    before: Option<Uuid>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Agent {
    id: Uuid,
    agent: Uuid,
    after: Option<AgentCursor>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AgentCursor {
    id: Uuid,
    turn: Uuid,
    #[schemars(range(min = 0))]
    position: i32,
}

macro_rules! agents_query {($cols:literal, $filter:literal)=>{concat!(
    "SELECT to_jsonb(s) FROM (SELECT a.id,a.name,CASE WHEN a.state='running' AND (r.state<>'running' OR r.cancel_requested) THEN 'ended' ELSE a.state END AS state ",$cols,
    " FROM mira_subagents a JOIN mira_runs r ON a.run_id=r.id JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
        WHERE c.owner=$1 AND c.id=$2 AND c.deleted_at IS NULL ",$filter,") s")};}

pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    match op {
        "mira_activity_list" => {
            let q: Timeline = serde_json::from_value(input)?;
            let kind = match q.kind {
                Kind::Tools => "tools",
                Kind::Notes => "notes",
                Kind::Timeline => "timeline",
            };
            sqlx::query_scalar::<_, Json<output::Timeline>>(include_str!("activity.sql"))
                .bind(owner)
                .bind(q.id)
                .bind(kind)
                .bind(q.agent_thread_id)
                .bind(q.before)
                .fetch_optional(pool)
                .await?
                .map(|r| json!(r.0))
                .ok_or_else(|| Error::missing("Run not found."))
        }
        "mira_activity_output" => {
            let q: Command = serde_json::from_value(input)?;
            sqlx::query_scalar::<_,Json<output::Streams>>("SELECT jsonb_build_object('stdout',t.command_record->>'stdout','stderr',t.command_record->>'stderr','log',t.command_record->>'log')
                FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
                WHERE r.owner=$1 AND r.id=$2 AND t.id=$3 AND r.manual AND r.automation_id IS NULL AND c.deleted_at IS NULL AND t.command_record IS NOT NULL")
                .bind(owner).bind(q.id).bind(q.receipt_id).fetch_optional(pool).await?.map(|r|json!(r.0)).ok_or_else(||Error::missing("Command output is unavailable."))
        }
        "mira_activity_subagents" => {
            let q: Agents = serde_json::from_value(input)?;
            let mut rows = sqlx::query_scalar::<_, Json<output::Agent>>(agents_query!(
                "",
                "AND ($3::uuid IS NULL OR a.id<$3) ORDER BY a.id DESC LIMIT 25"
            ))
            .bind(owner)
            .bind(q.id)
            .bind(q.before)
            .fetch_all(pool)
            .await?;
            let more = rows.len() > 24;
            rows.truncate(24);
            let next_cursor = rows.last().filter(|_| more).map(|r| r.id);
            Ok(json!(super::output::Page {
                rows: rows.into_iter().map(|r| r.0).collect(),
                next_cursor
            }))
        }
        "mira_activity_subagent" => {
            let q: Agent = serde_json::from_value(input)?;
            if q.after.as_ref().is_some_and(|c| c.position < 0) {
                return Err(Error::bad("Invalid message position."));
            }
            let row=sqlx::query_scalar::<_,Json<output::Details>>(agents_query!(r#",a.run_id AS "runId",a.thread_id AS "threadId",a.model,a.effort,
                CASE WHEN NOT EXISTS(SELECT 1 FROM mira_subagent_messages m WHERE m.agent_id=a.id AND m.role='user') THEN a.assignment END AS assignment,
                CASE WHEN NOT EXISTS(SELECT 1 FROM mira_subagent_messages m WHERE m.agent_id=a.id AND m.role='assistant') THEN a.reply END AS reply"#,"AND a.id=$3"))
                .bind(owner).bind(q.id).bind(q.agent).fetch_optional(pool).await?.ok_or_else(||Error::missing("Subagent not found."))?;
            let mut messages=sqlx::query_scalar::<_,Json<output::Message>>("SELECT to_jsonb(s) FROM (
                SELECT m.id,m.provider_turn AS turn,m.position,m.role,m.content FROM mira_subagent_messages m JOIN mira_subagents a ON a.id=m.agent_id
                JOIN mira_runs r ON r.id=a.run_id JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
                WHERE c.owner=$1 AND c.id=$2 AND a.id=$3 AND c.deleted_at IS NULL AND ($4::uuid IS NULL OR (m.provider_turn,m.position,m.id)>($5,$6,$4))
                ORDER BY m.provider_turn,m.position,m.id LIMIT 25) s").bind(owner).bind(q.id).bind(q.agent)
                .bind(q.after.as_ref().map(|c|c.id)).bind(q.after.as_ref().map(|c|c.turn.to_string())).bind(q.after.as_ref().map(|c|c.position))
                .fetch_all(pool).await?;
            let more = messages.len() > 24;
            messages.truncate(24);
            let next_cursor = messages.last().filter(|_| more).map(|m| output::Next {
                id: m.id,
                turn: &m.turn,
                position: m.position,
            });
            Ok(json!(output::Transcript {
                agent: row.0,
                messages: messages.iter().map(|r| &r.0).collect(),
                next_cursor
            }))
        }
        _ => Err(Error::missing("Unknown activity operation.")),
    }
}
