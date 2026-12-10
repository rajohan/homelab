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
    before: Option<Uuid>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Command {
    id: Uuid,
    receipt_id: Uuid,
}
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
        _ => Err(Error::missing("Unknown activity operation.")),
    }
}
