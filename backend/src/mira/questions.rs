use super::runs::agent_name;
use super::*;
use chrono::{SecondsFormat, Utc};
use serde::Serialize;
use sqlx::Row;
use std::collections::{BTreeMap, HashSet};

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Pending {
    id: Uuid,
    tool: String,
    input_hash: String,
    input: serde_json::Map<String, Value>,
    created_at: String,
    message: Option<String>,
    /// Who requested this decision, as shown in the operator inbox.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    decision: Option<proposals::Review>,
}

#[derive(Serialize, JsonSchema)]
#[serde(
    tag = "state",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Asked {
    AwaitingAnswer {
        request_id: Uuid,
        message: &'static str,
    },
}

#[derive(Serialize, JsonSchema)]
#[serde(tag = "state", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Answered {
    Answered,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Question {
    #[schemars(regex(pattern = "^[a-z][a-z0-9_]{0,63}$"))]
    id: String,
    #[schemars(schema_with = "title_schema")]
    title: String,
    #[serde(default)]
    #[schemars(schema_with = "options_schema")]
    options: Vec<String>,
}
const TITLE_LIMIT: usize = 1000;
const OPTION_LIMIT: usize = 240;
const OPTION_COUNT: usize = 6;

fn normalized_text(limit: usize) -> schemars::Schema {
    schemars::json_schema!({
        "type":"string", "minLength":1, "x-maxUtf16Length":limit,
        "allOf":[{"pattern":r"\S"},{"pattern":r"^[^\u0000\p{Cs}]*$"}]
    })
}

fn title_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    if generator.contract().is_serialize() {
        normalized_text(TITLE_LIMIT)
    } else {
        schemars::json_schema!({"type":"string","minLength":1,"maxLength":TITLE_LIMIT})
    }
}

fn options_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    let item = if generator.contract().is_serialize() {
        normalized_text(OPTION_LIMIT)
    } else {
        schemars::json_schema!({"type":"string"})
    };
    schemars::json_schema!({"type":"array","maxItems":OPTION_COUNT,"items":item})
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Request {
    #[schemars(length(min = 1, max = 3))]
    questions: Vec<Question>,
    /// Brief visible results, including units and exit status. If the operator
    /// asked to defer the numbers, report only scope and outcome here.
    /// Never include credentials or transcripts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 768))]
    findings: Option<String>,
}
// The MCP proposal list stores every tool's input as an object. For questions
// that object is the request normalized by ask(). Historical rows can omit options.
pub(crate) fn proposal_questions_transport() -> Value {
    let mut output = crate::mcp::serialized_schema::<Request>();
    let array = &mut output["properties"]["questions"];
    array["x-uniqueBy"] = "id".into();
    let mut input = output.clone();
    input["properties"]["questions"]["items"]["required"]
        .as_array_mut()
        .expect("required question fields")
        .retain(|field| field != "options");
    json!({"name":"proposalQuestions","transport":"mcp-field","tool":"mira_request_user_input",
        "container":"mira_proposals_list","field":"input","inputSchema":input,"outputSchema":output})
}

impl Request {
    fn normalize(input: Value) -> Result<Self, Error> {
        let mut q: Self = serde_json::from_value(input)?;
        if let Some(findings) = &mut q.findings {
            *findings = bounded(findings, 1, 768)?.to_owned();
            if activity::record::private(findings)
                || activity::record::clean(findings) != *findings
            {
                return Err(Error::bad(
                    "Summarize only non-sensitive facts in plain text.",
                ));
            }
        }
        if !(1..=3).contains(&q.questions.len()) {
            return Err(Error::bad("Provide one to three questions."));
        }
        let mut ids = HashSet::new();
        for item in &mut q.questions {
            let id = item.id.as_bytes();
            if !(1..=64).contains(&id.len())
                || !id[0].is_ascii_lowercase()
                || !id
                    .iter()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
                || !ids.insert(&item.id)
            {
                return Err(Error::bad("Use a unique identifier for each question."));
            }
            item.title = bounded(&item.title, 1, TITLE_LIMIT)?.to_owned();
            if item.options.len() > OPTION_COUNT {
                return Err(Error::bad("Supply at most six choices per question."));
            }
            for option in &mut item.options {
                *option = bounded(option, 1, OPTION_LIMIT)?.to_owned();
            }
        }
        Ok(q)
    }
    fn activity(&self, answered: bool) -> Value {
        let n = self.questions.len();
        let log = if answered {
            format!("Request\nQuestions: {n}\n\nResult\nState: answered\nCount: {n}")
        } else {
            format!("Questions: {n}")
        };
        json!({"kind":"tool","text":"Ask a question","target":"","exitCode":null,"hasOutput":true,"withheld":false,"truncated":false,"log":log,"stdout":"","stderr":""})
    }
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Answer {
    id: Uuid,
    input_hash: String,
    answers: BTreeMap<String, String>,
    call: Option<CallAnswer>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CallAnswer {
    request: voice::Check,
    lines: BTreeMap<String, Uuid>,
}

pub(super) const OPS: &[Operation] = &[
    Operation::operator::<Empty>(
        "mira_proposals_inbox",
        "List active conversations with questions or changes waiting for the operator.",
    ),
    Operation::operator::<Request>(
        "mira_request_user_input",
        "Show one to three questions in the dashboard with up to six options each. Include concise findings when they help the operator choose. Respect requests to defer details. Never paste command logs or credentials. Continue independent work while awaiting answers. Use the relevant approval flow for actions.",
    ),
    Operation::operator::<Record>(
        "mira_proposals_list",
        "Read pending questions and proposed changes in an active conversation.",
    ),
    Operation::operator::<Answer>(
        "mira_proposals_answer",
        "Answer a displayed question and resume the conversation.",
    ),
];

pub(super) async fn ask(pool: &PgPool, input: Value) -> Result<Value, Error> {
    let principal = super::active_run()?;
    let rid = RECEIPT
        .try_with(|id| *id)
        .map_err(|_| Error::forbidden("An active tool call is required."))?;
    let q = Request::normalize(input)?;
    let mut tx = pool.begin().await?;
    proposals::lock_owner(&mut tx, principal.owner()).await?;
    let total:i64=sqlx::query_scalar("SELECT count(*) FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id WHERE r.owner=$1 AND r.conversation_id=$2 AND t.state='awaiting_approval' AND t.created_at>now()-interval '24 hours'").bind(principal.owner()).bind(principal.chat()).fetch_one(&mut *tx).await?;
    if total >= 20 {
        return Err(Error::precondition(
            "There are already twenty pending requests. Wait for an answer.",
        ));
    }
    let saved=sqlx::query("UPDATE mira_tool_receipts t SET state='awaiting_approval',proposal=$4,input_hash=$5,command_record=$6,message='Waiting for your answer.',finished_at=clock_timestamp()
        WHERE id=$1 AND tool='mira_request_user_input' AND state='running' AND run_id IN (
          SELECT id FROM mira_runs WHERE id=$2 AND lease_token=$3 AND manual AND automation_id IS NULL AND owner=$7 AND conversation_id=$8
          AND state='running' AND NOT cancel_requested AND lease_expires_at>clock_timestamp() FOR UPDATE)")
        .bind(rid).bind(principal.id()).bind(principal.lease()).bind(json!(q)).bind(turns::fingerprint(&q)?).bind(q.activity(false)).bind(principal.owner()).bind(principal.chat()).execute(&mut *tx).await?;
    if saved.rows_affected() != 1 {
        return Err(Error::conflict("The question lost its run lease."));
    }
    crate::events::append(
        &mut tx,
        principal.owner(),
        "conversation.question_requested",
        &principal.chat().to_string(),
    )
    .await?;
    crate::events::append(
        &mut tx,
        principal.owner(),
        "attention.question",
        &principal.chat().to_string(),
    )
    .await?;
    tx.commit().await?;
    Ok(json!(Asked::AwaitingAnswer {
        request_id: rid,
        message: "The card is waiting for the operator. Continue any independent work now. Do not repeat the question or proceed with dependent steps. If nothing else is possible, say what is blocked. The answer returns to this conversation."
    }))
}

// The overview and the chat must agree on ownership, expiry, cancellation and revocation.
macro_rules! pending_requests {
    () => {
    "
       FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id JOIN mira_conversations c ON c.id=r.conversation_id
       WHERE r.owner=$1 AND c.owner=$1 AND c.deleted_at IS NULL AND c.archived_at IS NULL
       AND ((t.proposal->>'oneUse' IS DISTINCT FROM 'true' AND t.tool NOT IN ('mira_homelab_ssh','mira_github_cli','mira_homelab_terminal')) OR (r.state='running' AND r.lease_expires_at>clock_timestamp()
         AND t.proposal->>'conversationVersion'=c.version::text AND (t.proposal->'expires')>to_jsonb(extract(epoch FROM clock_timestamp()))))
       AND ((t.proposal->>'oneUse' IS DISTINCT FROM 'true' AND t.tool NOT IN ('mira_homelab_command','mira_homelab_ssh','mira_github_cli','mira_homelab_terminal','mira_service_restart_propose','mira_backup_propose','mira_mail_organize_propose','mira_request_user_input')) OR (r.manual AND r.automation_id IS NULL AND r.state IN ('running','completed') AND NOT r.cancel_requested
         AND (t.tool='mira_request_user_input' OR r.approval_revoked_at::text IS NOT DISTINCT FROM t.proposal->>'permissionEpoch')
         AND NOT EXISTS(SELECT FROM mira_tasks task WHERE task.id=r.task_id AND task.owner=r.owner AND (task.deleted_at IS NOT NULL OR task.work_stopped_at>=r.created_at))))
       AND t.state='awaiting_approval' AND t.proposal IS NOT NULL AND t.created_at>now()-interval '24 hours'"
    };
}

pub(super) use pending_requests;

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct InboxEntry {
    conversation_id: Uuid,
    title: String,
    agent: Option<String>,
    question: bool,
    /// Opaque key of the first matching request in the chat. Navigation only.
    request: String,
    /// Decisions grouped under this agent, conversation and request type.
    count: i64,
}

/// Return only routing metadata. Payloads and the actual review stay in the chat.
pub(super) async fn inbox(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    let _: Empty = serde_json::from_value(input)?;
    let entries = sqlx::query_scalar::<_, sqlx::types::Json<InboxEntry>>(concat!(
        include_str!("integration_records/drafts.sql"),
        r#", waiting AS (SELECT c.id AS "conversationId", c.title,
            "#,
        agent_name!(),
        r#",
            t.tool='mira_request_user_input' AS question, t.created_at,
            'proposal:'||t.id AS request, t.id AS proposal, NULL::text AS kind, NULL::uuid AS draft
         "#,
        pending_requests!(),
        r#" UNION ALL
             SELECT c.id, c.title, "#,agent_name!(),r#", false, d.created_at,
                 'action:'||d.kind||':'||d.id, NULL, d.kind, d.id
             FROM owned d JOIN mira_conversations c ON c.id=d.chat
             LEFT JOIN mira_tool_receipts t ON t.id=d.receipt
             LEFT JOIN mira_runs r ON r.id=t.run_id AND r.owner=c.owner AND r.conversation_id=c.id
             WHERE c.archived_at IS NULL
         )
         SELECT to_jsonb(q) FROM (
             -- Match the chat's proposal order, then the newest page of drafts.
             SELECT "conversationId",title,agent,question,count(*) AS count,
                 (array_agg(request ORDER BY proposal ASC NULLS LAST,created_at DESC,draft DESC,kind DESC))[1] AS request
             FROM waiting
             GROUP BY "conversationId",title,agent,question
             ORDER BY min(created_at),"conversationId",agent,question) q"#
    ))
    .bind(owner)
    .bind(integration_records::reviews::allowed_kinds())
    .fetch_all(pool)
    .await?;
    Ok(json!(entries))
}

pub(super) async fn list(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    let q: Record = serde_json::from_value(input)?;
    let rows:Vec<sqlx::types::Json<Pending>>=sqlx::query_scalar(concat!("SELECT to_jsonb(p) FROM (
       SELECT t.id,t.tool,t.input_hash AS \"inputHash\",t.proposal AS input,t.created_at::text AS \"createdAt\",t.message,
         ", agent_name!(), pending_requests!(), " AND c.id=$2 ORDER BY t.id LIMIT 20) p"))
       .bind(owner).bind(q.id).fetch_all(pool).await?;
    let rows = rows
        .into_iter()
        .map(|row| {
            let mut item = row.0;
            let payload = Value::Object(item.input.clone());
            item.decision = proposals::review(&item.tool, &payload, &item.input_hash);
            // The structured decision includes the complete review. The machine and
            // credential identifiers used to check revocation stay on the server.
            if item.tool == super::operations::backup::BACKUP {
                item.input.clear();
            }
            item
        })
        .collect::<Vec<_>>();
    Ok(json!(rows))
}

pub(super) async fn answer(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    let mut q: Answer = serde_json::from_value(input)?;
    if !proposals::valid_hash(&q.input_hash) || q.answers.len() > 3 {
        return Err(Error::bad("Invalid question response."));
    }
    for (key, value) in &mut q.answers {
        if key.len() > 64 {
            return Err(Error::bad("Invalid question identifier."));
        }
        *value = bounded(value, 1, 4000)?.to_owned();
    }
    let mut tx = pool.begin().await?;
    let key = format!("{owner}:{}", q.id);
    proposals::lock_request(&mut tx, owner, q.id).await?;
    let chat:Uuid=sqlx::query_scalar("SELECT c.id FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
        WHERE t.id=$1 AND r.owner=$2 AND t.tool='mira_request_user_input' AND c.deleted_at IS NULL AND c.archived_at IS NULL FOR UPDATE OF c")
        .bind(q.id).bind(owner).fetch_optional(&mut *tx).await?.ok_or_else(||Error::missing("Question or active conversation not found."))?;
    // The agent whose turn asked. One deleted since leaves its questions to Mira.
    let row=sqlx::query("SELECT t.state,t.input_hash,t.proposal,t.message,t.created_at>clock_timestamp()-interval '24 hours' AS fresh,
        (r.state IN ('running','completed') AND NOT r.cancel_requested AND NOT EXISTS(SELECT FROM mira_tasks task WHERE task.id=r.task_id AND task.owner=r.owner AND (task.deleted_at IS NOT NULL OR task.work_stopped_at>=r.created_at))) AS allowed,
        r.id AS run,a.id AS agent,r.settings->>'agent' AS original,
        coalesce(a.name,CASE WHEN r.settings->>'agent' IS NOT NULL THEN 'Former specialist'
            WHEN c.parent_run_id IS NOT NULL THEN 'Helper' ELSE 'Mira' END) AS asker
        FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id
        JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
        LEFT JOIN mira_agents a ON a.owner=r.owner AND a.id::text=r.settings->>'agent'
        WHERE t.id=$1 FOR UPDATE OF t,r").bind(q.id).fetch_one(&mut *tx).await?;
    if row.try_get::<String, _>("input_hash")? != q.input_hash {
        return Err(Error::conflict(
            "The question differs from the displayed request.",
        ));
    }
    let state: String = row.try_get("state")?;
    let response = json!(Answered::Answered);
    if state == "succeeded" {
        let previous: Option<String> = row.try_get("message")?;
        if previous
            .and_then(|s| serde_json::from_str::<Vec<(String, String)>>(&s).ok())
            .is_some_and(|pairs| {
                pairs.into_iter().collect::<BTreeMap<_, _>>() == q.answers
            })
        {
            tx.commit().await?;
            return Ok(response);
        }
    }
    if state != "awaiting_approval"
        || !row.try_get::<bool, _>("fresh")?
        || !row.try_get::<bool, _>("allowed")?
    {
        return Err(Error::conflict(
            "This question was already answered or is no longer active.",
        ));
    }
    let request = Request::normalize(row.try_get("proposal")?)?;
    if let Some(call) = &q.call {
        call.request
            .require_card(&mut tx, owner, q.id, &q.input_hash)
            .await?;
        if call.lines.is_empty()
            || call.lines.keys().any(|key| !q.answers.contains_key(key))
            || call.lines.values().collect::<HashSet<_>>().len() != call.lines.len()
        {
            return Err(Error::bad("Each spoken answer needs its own utterance."));
        }
    }
    if q.answers.len() != request.questions.len() {
        return Err(Error::bad("Answer every question before submitting."));
    }
    let asker = steering::Asker {
        run: row.try_get("run")?,
        agent: row.try_get("agent")?,
    };
    // Preserve the question's author even if only Mira can take the next turn.
    let original: Option<String> = row.try_get("original")?;
    let name: String = row.try_get("asker")?;
    let mut text = format!("Answers to {name}'s questions:\n\n");
    let mut parts = Vec::new();
    for (index, item) in request.questions.iter().enumerate() {
        let answer = q
            .answers
            .get(&item.id)
            .ok_or_else(|| Error::bad("Answer every question before submitting."))?;
        let line = q.call.as_ref().and_then(|call| call.lines.get(&item.id));
        let in_transcript = if let Some(line) = line {
            sqlx::query_scalar::<_,bool>(
                "SELECT EXISTS(SELECT FROM mira_messages WHERE conversation_id=$1 AND speech_id=$2
                    AND role='user' AND state='completed' AND content=$3)"
            ).bind(chat).bind(line).bind(answer).fetch_one(&mut *tx).await?
        } else {
            false
        };
        for (role, body) in [("assistant", &item.title), ("user", answer)] {
            let mut part = json!({"id":Uuid::now_v7(),"offset":text.chars().count(),"createdAt":Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true),"role":role});
            // A question names the agent that asked it. Mira's own questions name none.
            if role == "assistant"
                && let Some(agent) = &original
            {
                part["agent"] = json!(agent);
            }
            if in_transcript {
                part["inTranscript"] = json!(true);
            }
            parts.push(part);
            // Keep the note inside the first assistant span. In particular, it
            // never becomes the operator's answer in the action reviewer.
            if index == 0
                && role == "assistant"
                && let Some(findings) = &request.findings
            {
                text.push_str(findings);
                text.push_str("\n\n");
            }
            text.push_str(body);
            if role == "assistant" && line.is_some() && !item.options.is_empty() {
                // Keep the choices for replies such as "the second one".
                for (i, option) in item.options.iter().enumerate() {
                    text.push_str(&format!("\n{}. {option}", i + 1));
                }
            }
            text.push_str("\n\n");
        }
    }
    steering::send_response(&mut tx, owner, chat, q.id, text, Some(&asker)).await?;
    // Mark the whole response as speech, including queued continuations.
    sqlx::query("UPDATE mira_messages SET parts=$1,speech_id=$5 WHERE conversation_id=$2 AND id IN
             (SELECT user_message_id FROM mira_runs WHERE request_key=$3 AND owner=$4 UNION SELECT id FROM mira_chat_inputs WHERE request_key=$3 AND owner=$4)")
        .bind(json!(parts)).bind(chat).bind(&key).bind(owner).bind(q.call.map(|_|q.id)).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM mira_messages WHERE conversation_id=$1 AND id=$2 AND role='assistant' AND attachment_ids='[]'::jsonb").bind(chat).bind(q.id).execute(&mut *tx).await?;
    let answers = serde_json::to_string(&q.answers.iter().collect::<Vec<_>>())?;
    sqlx::query("UPDATE mira_tool_receipts SET state='succeeded',message=$2,command_record=$3,proposal=NULL,finished_at=clock_timestamp() WHERE id=$1").bind(q.id).bind(answers).bind(request.activity(true)).execute(&mut *tx).await?;
    crate::event(&mut tx, owner, "question.answered", &q.id.to_string()).await?;
    crate::events::append(
        &mut tx,
        owner,
        "conversation.question_answered",
        &chat.to_string(),
    )
    .await?;
    tx.commit().await?;
    Ok(response)
}
