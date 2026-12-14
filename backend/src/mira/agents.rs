mod starters;

use super::*;
use sqlx::PgConnection;

/// Agents one owner can keep. Their names and roles are listed to the model that delegates.
const LIMIT: i64 = 24;

pub(super) const OPS: &[Operation] = &[
    Operation::new::<Empty>(
        "mira_agents_list",
        "List the specialist agents the operator has set up, by name, title and role.",
        "mira:runs:read",
    ),
    Operation::new::<Record>(
        "mira_agents_read",
        "Read a specialist agent with its instructions.",
        "mira:agents:read",
    ),
    Operation::operator::<AgentProfile>(
        "mira_agents_save",
        "Create a specialist agent, or update a particular version of one.",
    ),
    Operation::operator::<Versioned>(
        "mira_agents_delete",
        "Delete a particular version of a specialist agent.",
    ),
    Operation::new::<Record>(
        "mira_agents_assignments",
        "List the work one conversation delegated, with the assignments those gave in turn, and their answers.",
        "mira:conversations:read",
    ),
    Operation::operator::<Delegate>(
        "mira_agents_delegate",
        "Give a bounded assignment to one of the operator's specialist agents, or to a helper on a model and thinking level you choose. It starts at once and you carry on; several can work at the same time. Call mira_wait when you need the answers. An answer you did not wait for comes to this conversation once your turn has ended. The assignment starts without this conversation, so state everything it needs. It can read. An agent the operator lets change things can also create and update tasks, appointments and reports. An agent the operator lets edit code works in the code workspace you have open: open it with mira_code_workspace_open first, and wait for that agent before you finish, because the workspace closes with your turn. A helper only reads. Neither can ask the operator, publish or send anything, so capture and publish edits yourself. Find agents with mira_agents_list.",
    ),
    Operation::operator::<Wait>(
        "mira_wait",
        "Wait for the assignments this conversation gave with mira_agents_delegate. It returns when one finishes, with every answer that is ready, each given once; when the operator writes, whose message then reaches you; or when `seconds` have passed. With nothing outstanding it returns at once, unless you give `seconds` to pause for that long. When you work on an assignment yourself, wait for every assignment you give before you answer: they stop when your turn ends.",
    ),
    Operation::operator::<Pass>(
        "mira_agents_pass",
        "Give the next turn in this channel's thread to its leader or one of its members. The agent answers here, where the operator and the other agents read it, after your reply is finished; it sees the conversation. Use it to bring in the agent whose role fits, to ask one a question, or to answer the agent that asked you. An agent the operator's message also addressed, by name or with @all, already answers in a turn of its own after yours: leave its part to it. Find agents with mira_agents_list.",
    ),
];

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Pass {
    /// The agent's name, as mira_agents_list gives it, or `Mira`.
    #[schemars(length(min = 1, max = 32))]
    agent: String,
    /// What you ask of that agent. It is shown in the conversation as written by you.
    #[schemars(length(min = 1, max = 16000))]
    message: String,
}

#[derive(serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Passed {
    /// The agent that answers next.
    agent: String,
    /// How many more times this request can be passed on before the operator writes again.
    remaining: i64,
}

/// How many times agents may pass one request of the operator's between them.
const PASSES: i64 = 8;

/// Give the next turn in the run's conversation to another agent.
///
/// @param tx The product transaction holding the conversation, run and receipt.
/// @param who The running turn that passes the conversation on.
/// @param input The agent and what is asked of it.
pub(super) async fn pass(
    tx: &mut turns::Tx<'_>,
    who: &authority::RunPrincipal,
    input: Value,
) -> Result<Value, Error> {
    let q: Pass = serde_json::from_value(input)?;
    let message = bounded(&q.message, 1, 16000)?;
    let owner = who.owner();
    // The run's own agent, and the agent the conversation gives a message without a name.
    let (current, default) = sqlx::query_as::<_, (Option<String>, Option<String>)>(
        "SELECT CASE WHEN r.settings->>'agent' IS NOT NULL THEN coalesce(
                    (SELECT a.name FROM mira_agents a WHERE a.owner=r.owner AND a.id::text=r.settings->>'agent'),'Former specialist') END,
                (SELECT a.name FROM mira_agents a WHERE a.owner=c.owner AND a.id::text=c.settings->>'agent')
         FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
         WHERE r.owner=$1 AND r.id=$2 AND r.lease_token=$3 AND r.state='running'
             AND NOT r.cancel_requested AND c.parent_run_id IS NULL
             AND c.archived_at IS NULL AND c.deleted_at IS NULL
         FOR UPDATE OF c",
    )
    .bind(owner)
    .bind(who.id())
    .bind(who.lease())
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| Error::forbidden("This run can no longer pass its conversation on."))?;
    let sender = current.unwrap_or_else(|| "Mira".into());
    let wanted = q.agent.trim().trim_start_matches('@');
    // No agent stands for Mira, as in the addressees of a message.
    let (id, agent) = if wanted.eq_ignore_ascii_case("mira") {
        if let Some(default) = default {
            return Err(Error::precondition(&format!(
                "This conversation belongs to the agent {default}, which answers messages without a name. Pass to {default} instead."
            )));
        }
        (None, "Mira".to_owned())
    } else {
        let (id, name) = sqlx::query_as::<_, (Uuid, String)>(
            "SELECT id,name FROM mira_agents WHERE owner=$1 AND lower(name)=lower($2)",
        )
        .bind(owner)
        .bind(wanted)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| {
            Error::missing("No agent has this name. Read mira_agents_list.")
        })?;
        (Some(id), name)
    };
    if agent == sender {
        return Err(Error::bad(
            "You are that agent. Answer in your reply instead.",
        ));
    }
    // Several agents answer only in a channel's thread, and there only its leader and
    // members.
    let voices = voices(tx, owner, who.chat()).await?;
    if voices.is_empty() {
        return Err(Error::forbidden(
            "Only a channel's thread can be passed to another agent.",
        ));
    }
    if !voices.iter().any(|(_, voice)| voice.agent == id) {
        return Err(Error::precondition(&format!(
            "{agent} is not a member of this channel. Pass to its leader or a member."
        )));
    }
    // An addressee still to answer has its turn before anything passed on, so it would
    // answer twice.
    let due = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM mira_addressees WHERE owner=$1 AND conversation_id=$2
             AND agent IS NOT DISTINCT FROM $3 AND state='pending')",
    )
    .bind(owner)
    .bind(who.chat())
    .bind(id)
    .fetch_one(&mut **tx)
    .await?;
    if due {
        return Err(Error::conflict(&format!(
            "{agent} already answers in a turn of its own after this one, as the operator's message addressed it. Leave its part to {agent}."
        )));
    }
    // Named once, at the start, so nothing the message opens with is read as an addressee.
    let request = unnamed(message, &agent);
    if request.is_empty() {
        return Err(Error::bad(&format!("Write what you ask of {agent}.")));
    }
    let text = format!("@{agent} {request}");
    let waiting = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM mira_chat_inputs WHERE run_id=$1 AND handoff AND state IN ('pending','sending'))",
    )
    .bind(who.id())
    .fetch_one(&mut **tx)
    .await?;
    if waiting {
        return Err(Error::conflict(
            "This turn has already passed the conversation on. One agent answers next; it can pass it on in turn.",
        ));
    }
    // Counted since the operator last wrote, so agents cannot keep each other going.
    let passed = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM mira_messages m WHERE m.conversation_id=$1 AND m.role='user'
             AND m.sender IS NOT NULL AND m.id>coalesce((SELECT o.id FROM mira_messages o
                 WHERE o.conversation_id=$1 AND o.role='user' AND o.sender IS NULL
                     AND o.state<>'queued' ORDER BY o.id DESC LIMIT 1),'00000000-0000-0000-0000-000000000000'::uuid)",
    )
    .bind(who.chat())
    .fetch_one(&mut **tx)
    .await?;
    if passed >= PASSES {
        return Err(Error::precondition(
            "The agents have passed this request on as often as one request allows. Give the operator your answer now.",
        ));
    }
    steering::pass(tx, owner, who.chat(), who.id(), &text, &sender, None).await?;
    Ok(json!(Passed {
        agent,
        remaining: PASSES - passed - 1,
    }))
}

/// The message without the agent's own `@Name` it may open with, once or repeated, since
/// the turn passed on names the agent itself. A name not followed by white space, such
/// as `@Name:`, is kept.
fn unnamed<'a>(message: &'a str, name: &str) -> &'a str {
    let mut rest = message;
    while let Some(after) = rest.strip_prefix('@') {
        let word = after
            .find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'))
            .unwrap_or(after.len());
        let tail = &after[word..];
        if after[..word].to_lowercase() != name.to_lowercase()
            || !(tail.is_empty() || tail.starts_with(char::is_whitespace))
        {
            break;
        }
        rest = tail.trim_start();
    }
    rest
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Delegate {
    /// The specialist agent's name, as mira_agents_list gives it. Leave out to give the
    /// assignment to a helper.
    #[schemars(length(min = 1, max = 32))]
    agent: Option<String>,
    /// What to find out or produce, with all the context it needs.
    #[schemars(length(min = 1, max = 16000))]
    assignment: String,
    /// The model a helper works on. Leave out for the model this run works on. An agent
    /// works on its own.
    model: Option<String>,
    /// The helper's thinking level for that model.
    effort: Option<String>,
}

#[derive(serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Delegated {
    /// Who works on the assignment: the agent, or `Helper`.
    agent: String,
    /// The conversation the assignment is worked on in.
    conversation_id: Uuid,
    /// Assignments given in this conversation whose answers are still to come, this one
    /// included.
    outstanding: i64,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Wait {
    /// The longest to wait, in seconds. Leave out to wait for delegated work, up to ten
    /// minutes.
    #[schemars(range(min = 1, max = 600))]
    seconds: Option<u64>,
}

#[derive(serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Waited {
    /// Why the wait ended.
    woke: Woke,
    /// The assignments that finished, with their answers. Each is given once.
    finished: Vec<Report>,
    /// The assignments still being worked on.
    working: Vec<Working>,
}

/// Why a wait ended.
#[derive(serde::Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum Woke {
    /// An assignment finished.
    Finished,
    /// The operator wrote. The message follows as an update, or as the next turn when it
    /// carries files.
    Operator,
    /// The time given has passed.
    Elapsed,
    /// No assignment is outstanding, and no time was given.
    Idle,
}

/// A finished assignment, as the conversation that gave it receives it.
#[derive(serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Report {
    agent: String,
    /// The conversation the assignment was worked on in.
    conversation_id: Uuid,
    /// How its run ended: completed, failed, interrupted or needs_attention.
    state: String,
    /// The final answer. Empty when the run did not complete.
    reply: String,
    /// Whether the answer was longer than what is returned here.
    truncated: bool,
    /// Why the run did not complete, when it says.
    message: Option<String>,
}

/// An assignment still being worked on.
#[derive(serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Working {
    agent: String,
    conversation_id: Uuid,
    /// queued or running.
    state: String,
}

/// One assignment of a conversation's delegated work, as its pane shows it.
#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Assignment {
    /// The conversation the assignment was worked on in.
    conversation_id: Uuid,
    /// The conversation that gave it: the one asked about, or an assignment's.
    asked_in: Uuid,
    /// 1 for work the conversation gave, 2 and 3 for what that work gave in turn.
    depth: i16,
    /// The agent, or `Helper`.
    agent: String,
    /// Whether a helper works on it rather than one of the operator's agents.
    helper: bool,
    /// The model the assignment works on, once its run has started.
    model: Option<String>,
    assignment: String,
    /// The state of the assignment's run.
    state: super::conversations::output::RunState,
    /// Whether the worker has been asked to stop this run.
    cancel_requested: bool,
    reply: String,
    message: Option<String>,
    created_at: String,
    finished_at: Option<String>,
}

/// Assignments one run may give.
const ASSIGNMENTS: i64 = 8;
/// How deep assignments nest: an assignment's assignment's assignment, and no further.
/// Each depth has an executor lane of its own, so work waiting on deeper work never
/// holds the slots that work needs.
const DEPTH: i16 = 3;
/// Characters of an answer returned to the conversation that asked.
const ANSWER: usize = 32_000;
/// Bytes of answers one wait returns, within what a tool result may hold. Answers that do
/// not fit wait for the next.
const REPORTS: usize = 160_000;
/// The longest one wait lasts, below the time a provider gives a tool call.
const WAIT: u64 = 600;
/// Who works on an assignment given to no agent.
const HELPER: &str = "Helper";

/// Stops the assignments whose asking run can no longer take their answers: the operator
/// stopped it, its conversation was archived or deleted, or it worked on an assignment
/// itself and ended. Follow their assignments in the same pass, including queued
/// descendants. An answer no one can take any more counts as reported.
///
/// @param pool Database the runs are recorded in.
pub(super) async fn recall(pool: &PgPool) -> Result<(), Error> {
    // The executor claims an assignment, and a run keeps its permissions, on the same
    // condition about the run that asked.
    sqlx::query(
        concat!("WITH RECURSIVE stopped AS (
            SELECT r.id,r.owner FROM mira_runs r
            JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
            WHERE c.parent_run_id IS NOT NULL AND r.state IN ('queued','running')
                AND NOT r.cancel_requested
                AND NOT EXISTS(SELECT 1 FROM mira_runs p
                    JOIN mira_conversations pc ON pc.id=p.conversation_id AND pc.owner=p.owner
                    WHERE p.id=c.parent_run_id AND p.owner=r.owner AND ", live_parent!(), " AND pc.deleted_at IS NULL AND pc.archived_at IS NULL
                        AND (p.state='running' OR (pc.depth=0
                            AND p.state IN ('completed','failed','needs_attention'))))
            UNION
            SELECT r.id,r.owner FROM stopped p
            JOIN mira_conversations c ON c.parent_run_id=p.id AND c.owner=p.owner
            JOIN mira_runs r ON r.conversation_id=c.id AND r.owner=c.owner
            WHERE r.state IN ('queued','running') AND NOT r.cancel_requested),
         gone AS (
            SELECT r.id FROM mira_runs r JOIN stopped s ON s.id=r.id AND s.owner=r.owner
            WHERE r.state IN ('queued','running') AND NOT r.cancel_requested
            FOR UPDATE OF r SKIP LOCKED),
         ended AS (
            UPDATE mira_runs r SET cancel_requested=true,
                state=CASE WHEN r.state='queued' THEN 'interrupted' ELSE r.state END,
                finished_at=CASE WHEN r.state='queued' THEN now() ELSE r.finished_at END,
                message=CASE WHEN r.state='queued'
                    THEN 'The run that delegated this assignment stopped.' ELSE r.message END
            FROM gone g WHERE r.id=g.id
            RETURNING r.assistant_message_id,r.state)
         UPDATE mira_messages m SET state='interrupted' FROM ended e
         WHERE m.id=e.assistant_message_id AND e.state='interrupted'"),
    )
    .execute(pool)
    .await?;
    sqlx::query(
        concat!("UPDATE mira_conversations c SET reported_at=clock_timestamp()
         FROM mira_runs p JOIN mira_conversations pc ON pc.id=p.conversation_id AND pc.owner=p.owner
         WHERE p.id=c.parent_run_id AND p.owner=c.owner AND c.reported_at IS NULL
             AND (NOT ", live_parent!(), " OR p.state='interrupted' OR pc.deleted_at IS NOT NULL
                 OR (pc.depth>0 AND p.state<>'running'))
             AND NOT EXISTS(SELECT 1 FROM mira_runs x WHERE x.conversation_id=c.id
                 AND x.owner=c.owner AND x.state IN ('queued','running'))"),
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// The agent's answer without what it said while working. A stored reply is its parts
/// joined by a blank line, each part recorded with the character it starts at.
fn answer(content: &str, parts: &Value) -> String {
    let parts = parts.as_array().map(Vec::as_slice).unwrap_or_default();
    if !parts.iter().any(|part| part["commentary"] == true) {
        return content.to_owned();
    }
    let text: Vec<char> = content.chars().collect();
    let start = |part: &Value| {
        usize::try_from(part["offset"].as_u64().unwrap_or(0))
            .unwrap_or(0)
            .min(text.len())
    };
    let mut kept = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        if part["commentary"] == true {
            continue;
        }
        let from = start(part);
        let to = parts
            .get(index + 1)
            .map_or(text.len(), |next| start(next).saturating_sub(2))
            .max(from);
        kept.push(text[from..to].iter().collect::<String>());
    }
    kept.join(
        "

",
    )
}

/// A finished assignment taken for the conversation that gave it.
struct Done {
    report: Report,
    /// The run that gave it.
    asker: Uuid,
    /// Who gave it: the asking run's agent, or Mira.
    addressee: String,
    /// The start of the assignment, which says what the answer is to.
    excerpt: String,
}

/// Takes up to `limit` assignments given in `chat` that have finished and were not
/// reported yet, as many as fit in `budget` bytes of their reports and at least one, and
/// marks them reported. The rest stay for the next collection.
async fn collect(
    db: &mut PgConnection,
    owner: &str,
    chat: Uuid,
    limit: i64,
    budget: usize,
) -> Result<Vec<Done>, Error> {
    type Row = (
        Uuid,
        String,
        Uuid,
        String,
        String,
        Option<String>,
        String,
        Value,
        String,
    );
    let rows = sqlx::query_as::<_, Row>(
        concat!("WITH done AS (
            SELECT c.id,c.parent_run_id FROM mira_conversations c
            JOIN mira_runs p ON p.id=c.parent_run_id AND p.owner=c.owner
            WHERE c.owner=$1 AND p.conversation_id=$2 AND c.reported_at IS NULL
                AND c.deleted_at IS NULL AND c.archived_at IS NULL
                AND ", live_parent!(), "
                AND p.state IN ('running','completed','failed','needs_attention')
                AND NOT EXISTS(SELECT 1 FROM mira_runs x WHERE x.conversation_id=c.id
                    AND x.owner=c.owner AND x.state IN ('queued','running'))
            ORDER BY c.id LIMIT $3 FOR UPDATE OF c SKIP LOCKED)
         SELECT t.id,coalesce(a.name,CASE WHEN r.settings->>'agent' IS NULL THEN 'Helper' ELSE 'Former specialist' END),
             t.parent_run_id,
             coalesce((SELECT g.name FROM mira_agents g WHERE g.owner=p.owner
                 AND g.id::text=p.settings->>'agent'),'Mira'),
             r.state,r.message,m.content,m.parts,left(u.content,120)
         FROM done t
         JOIN mira_runs p ON p.id=t.parent_run_id
         JOIN LATERAL (SELECT * FROM mira_runs r WHERE r.conversation_id=t.id AND r.owner=$1
             ORDER BY r.id DESC LIMIT 1) r ON true
         JOIN mira_messages u ON u.id=r.user_message_id
         JOIN mira_messages m ON m.id=r.assistant_message_id
         LEFT JOIN mira_agents a ON a.owner=$1 AND a.id::text=r.settings->>'agent'
         ORDER BY t.id"),
    )
    .bind(owner)
    .bind(chat)
    .bind(limit)
    .fetch_all(&mut *db)
    .await?;
    let mut taken = Vec::new();
    let mut size = 0;
    for (id, agent, asker, addressee, state, message, content, parts, excerpt) in rows {
        let completed = state == "completed";
        let full = answer(&content, &parts);
        let reply: String = full.chars().take(ANSWER).collect();
        let done = Done {
            report: Report {
                agent,
                conversation_id: id,
                truncated: completed && reply.len() < full.len(),
                reply: if completed { reply } else { String::new() },
                state,
                message,
            },
            asker,
            addressee,
            excerpt: excerpt.split_whitespace().collect::<Vec<_>>().join(" "),
        };
        size += serde_json::to_string(&done.report)?.len();
        if !taken.is_empty() && size > budget {
            break;
        }
        taken.push(done);
    }
    let ids: Vec<Uuid> = taken
        .iter()
        .map(|done| done.report.conversation_id)
        .collect();
    sqlx::query(
        "UPDATE mira_conversations SET reported_at=clock_timestamp()
         WHERE owner=$1 AND id=ANY($2)",
    )
    .bind(owner)
    .bind(&ids)
    .execute(&mut *db)
    .await?;
    Ok(taken)
}

/// The assignments given in `chat` that are still being worked on.
async fn working(
    db: &mut PgConnection,
    owner: &str,
    chat: Uuid,
) -> Result<Vec<Working>, Error> {
    let rows = sqlx::query_as::<_, (Uuid, String, String)>(
        concat!("SELECT c.id,coalesce(a.name,CASE WHEN r.settings->>'agent' IS NULL THEN 'Helper' ELSE 'Former specialist' END),r.state
         FROM mira_conversations c
         JOIN mira_runs p ON p.id=c.parent_run_id AND p.owner=c.owner
         JOIN mira_runs r ON r.conversation_id=c.id AND r.owner=c.owner
             AND r.state IN ('queued','running')
         LEFT JOIN mira_agents a ON a.owner=c.owner AND a.id::text=r.settings->>'agent'
         WHERE c.owner=$1 AND p.conversation_id=$2 AND c.reported_at IS NULL
             AND ", live_parent!(), "
             AND c.archived_at IS NULL AND c.deleted_at IS NULL
         ORDER BY c.id"),
    )
    .bind(owner)
    .bind(chat)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(conversation_id, agent, state)| Working {
            agent,
            conversation_id,
            state,
        })
        .collect())
}

/// Starts one assignment, for an agent or a helper, in a conversation of its own. It runs
/// on its own, and its answer goes to the conversation that gave it.
///
/// @param tx The product transaction holding the conversation, run and receipt.
/// @param who The run that delegates.
/// @param input Who works on the assignment, and the assignment.
/// @returns Who works on it and where.
pub(super) async fn delegate(
    tx: &mut turns::Tx<'_>,
    who: &authority::RunPrincipal,
    input: Value,
) -> Result<Value, Error> {
    let q: Delegate = serde_json::from_value(input)?;
    let assignment = bounded(&q.assignment, 1, 16000)?;
    if q.effort.is_some() && q.model.is_none() {
        return Err(Error::bad("Choose a model with the thinking level."));
    }
    let owner = who.owner();
    let (agent, name, own_model) = match q.agent.as_deref().map(str::trim) {
        Some(wanted) => {
            if q.model.is_some() {
                return Err(Error::bad(
                    "An agent works on its own model. Leave out the model, or the agent to give the assignment to a helper.",
                ));
            }
            let (id, name, model) = sqlx::query_as::<_, (Uuid, String, Option<String>)>(
                "SELECT id,name,model FROM mira_agents WHERE owner=$1 AND lower(name)=lower($2)",
            )
            .bind(owner)
            .bind(wanted)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or_else(|| {
                Error::missing("No agent has this name. Read mira_agents_list.")
            })?;
            (Some(id), name, model)
        }
        None => (None, HELPER.to_owned(), None),
    };
    let given = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM mira_conversations WHERE owner=$1 AND parent_run_id=$2",
    )
    .bind(owner)
    .bind(who.id())
    .fetch_one(&mut **tx)
    .await?;
    if given >= ASSIGNMENTS {
        return Err(Error::precondition(
            "This run has delegated as much as one run may. Continue with what the assignments returned.",
        ));
    }
    // The assignment's conversation recalls no more than the run that asked: what that run
    // was queued with and what every conversation from the operator's down to its own
    // allows now, whichever is narrower.
    let (queued, running, depth, memory_off, history_off) =
        sqlx::query_as::<_, (Value, Option<Value>, i16, bool, bool)>(
            "WITH RECURSIVE chain AS (
                SELECT c.id,c.owner,c.parent_run_id,c.settings,0 AS level FROM mira_runs r
                JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
                WHERE r.owner=$1 AND r.id=$2
                UNION ALL
                SELECT pc.id,pc.owner,pc.parent_run_id,pc.settings,chain.level+1 FROM chain
                JOIN mira_runs p ON p.id=chain.parent_run_id AND p.owner=chain.owner
                JOIN mira_conversations pc ON pc.id=p.conversation_id AND pc.owner=p.owner
                WHERE chain.level<3)
             SELECT r.settings,r.effective_settings,c.depth,
                 EXISTS(SELECT 1 FROM chain WHERE settings->>'useMemory'='false'),
                 EXISTS(SELECT 1 FROM chain WHERE settings->>'useHistory'='false')
             FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
             WHERE r.owner=$1 AND r.id=$2",
        )
    .bind(owner)
    .bind(who.id())
    .fetch_one(&mut **tx)
    .await?;
    if depth >= DEPTH {
        return Err(Error::precondition(
            "Assignments nest three deep at most. Do this part yourself.",
        ));
    }
    let mut settings =
        json!({"model":null,"effort":null,"serviceTier":null,"agent":agent});
    if q.model.is_some() {
        let pair = json!({"model":q.model,"effort":q.effort,"serviceTier":null});
        settings::validate(tx, &serde_json::from_value(pair)?, true).await?;
        settings["model"] = json!(q.model);
        settings["effort"] = json!(q.effort);
    } else if own_model.is_none() {
        // A helper, or an agent without a model of its own, works on the model and
        // thinking level the asking run runs on, a fallback model when its own could not
        // run it. An agent with its own model gets it, and its thinking level, when its
        // run starts.
        let on = running.as_ref().unwrap_or(&queued);
        settings["model"] = on["model"].clone();
        settings["effort"] = on["effort"].clone();
    }
    for (key, off) in [("useMemory", memory_off), ("useHistory", history_off)] {
        if queued[key] == false || off {
            settings[key] = json!(false);
        }
    }
    let chat = Uuid::now_v7();
    let title: String = assignment.chars().take(80).collect();
    sqlx::query(
        "INSERT INTO mira_conversations(id,owner,title,settings,parent_run_id,depth)
         VALUES($1,$2,$3,$4,$5,$6)",
    )
    .bind(chat)
    .bind(owner)
    .bind(format!("{name}: {}", title.trim()))
    .bind(settings)
    .bind(who.id())
    .bind(depth + 1)
    .execute(&mut **tx)
    .await?;
    let request = Uuid::now_v7();
    let hash = turns::fingerprint(&(chat, request, assignment))?;
    turns::enqueue(
        tx,
        owner,
        &format!("mira:{}", who.id()),
        turns::Turn {
            chat,
            request,
            hash: &hash,
            text: assignment,
            files: &[],
            device: None,
            manual: true,
            task: None,
            existing_message: None,
            to: turns::To::Mentions,
            ceiling: None,
        },
    )
    .await?;
    let outstanding = sqlx::query_scalar::<_, i64>(concat!(
        "SELECT count(*) FROM mira_conversations c
         JOIN mira_runs p ON p.id=c.parent_run_id AND p.owner=c.owner
         WHERE c.owner=$1 AND p.conversation_id=$2 AND c.reported_at IS NULL
             AND ",
        live_parent!(),
        "
             AND c.archived_at IS NULL AND c.deleted_at IS NULL"
    ))
    .bind(owner)
    .bind(who.chat())
    .fetch_one(&mut **tx)
    .await?;
    Ok(json!(Delegated {
        agent: name,
        conversation_id: chat,
        outstanding,
    }))
}

/// Waits until an assignment the run's conversation gave finishes, the operator writes,
/// or the time given passes, and returns the answers that are ready.
///
/// @param pool Database the runs are recorded in.
/// @param who The run that waits.
/// @param input The longest to wait.
/// @returns Why the wait ended, the answers taken, and what is still being worked on.
pub(super) async fn wait(
    pool: &PgPool,
    who: &authority::RunPrincipal,
    input: Value,
) -> Result<Value, Error> {
    let q: Wait = serde_json::from_value(input)?;
    let limit = q.seconds.unwrap_or(WAIT).clamp(1, WAIT);
    let until = tokio::time::Instant::now() + std::time::Duration::from_secs(limit);
    // Only a message sent after the wait began ends it. One sent before is already on its
    // way to the run.
    let since = Uuid::now_v7();
    let owner = who.owner();
    let mut title = None;
    loop {
        let mut tx = pool.begin().await?;
        let finished: Vec<Report> =
            collect(&mut tx, owner, who.chat(), ASSIGNMENTS, REPORTS)
                .await?
                .into_iter()
                .map(|done| done.report)
                .collect();
        let working = working(&mut tx, owner, who.chat()).await?;
        // Whatever became of the message since, delivered to this run as an update or not.
        let wrote = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM mira_chat_inputs WHERE owner=$1 AND conversation_id=$2
                 AND NOT handoff AND id>$3)",
        )
        .bind(owner)
        .bind(who.chat())
        .bind(since)
        .fetch_one(&mut *tx)
        .await?;
        let woke = if !finished.is_empty() {
            Some(Woke::Finished)
        } else if wrote {
            Some(Woke::Operator)
        } else if working.is_empty() && q.seconds.is_none() {
            Some(Woke::Idle)
        } else if tokio::time::Instant::now() >= until {
            Some(Woke::Elapsed)
        } else {
            None
        };
        if title.is_none() || woke.is_some() {
            let named = title
                .get_or_insert_with(|| wait_title(&working, q.seconds.map(|_| limit)));
            let outcome = woke
                .as_ref()
                .map(|why| wait_outcome(why, &finished, &working, limit))
                .unwrap_or_default();
            show_wait(&mut tx, who, named, &outcome, !finished.is_empty()).await?;
        }
        tx.commit().await?;
        if let Some(woke) = woke {
            return Ok(json!(Waited {
                woke,
                finished,
                working,
            }));
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        authority::RunPrincipal::check_lease(pool, who.id(), who.lease()).await?;
    }
}

/// Names what a wait is for: the agents whose answers it waits for, or a pause when
/// nothing is outstanding.
///
/// @param working The assignments still being worked on.
/// @param pause The seconds given, when the wait was given a time.
/// @returns The title of the wait's activity row.
fn wait_title(working: &[Working], pause: Option<u64>) -> String {
    let mut names: Vec<&str> = Vec::new();
    for entry in working {
        if !names.contains(&entry.agent.as_str()) {
            names.push(&entry.agent);
        }
    }
    match (names.as_slice(), pause) {
        ([], Some(seconds)) => format!("Pause · up to {}", span(seconds)),
        ([], None) => "Wait".into(),
        _ => format!("Wait for {}", spoken_list(&names)),
    }
}

/// Says how a wait ended, for the details of its activity row.
///
/// @param woke Why it ended.
/// @param finished The assignments whose answers it returned.
/// @param working The assignments still being worked on.
/// @param limit The longest it could last, in seconds.
/// @returns One line per fact.
fn wait_outcome(
    woke: &Woke,
    finished: &[Report],
    working: &[Working],
    limit: u64,
) -> String {
    let mut lines = vec![match woke {
        Woke::Finished => "Ended when an answer came.".to_owned(),
        Woke::Operator => "Ended when you wrote.".to_owned(),
        Woke::Elapsed => format!("Ended after {}.", span(limit)),
        Woke::Idle => "Nothing was outstanding.".to_owned(),
    }];
    lines.extend(finished.iter().map(|done| match done.state.as_str() {
        "completed" => format!("{} answered.", done.agent),
        state => format!("{} ended: {}.", done.agent, state.replace('_', " ")),
    }));
    lines.extend(
        working
            .iter()
            .map(|entry| format!("{} is still working.", entry.agent)),
    );
    lines.join("\n")
}

/// Keep the activity row and any consumed answers in the same transaction.
/// A wait is read-only until it actually takes an answer.
async fn show_wait(
    db: &mut PgConnection,
    who: &authority::RunPrincipal,
    title: &str,
    outcome: &str,
    took_answers: bool,
) -> Result<(), Error> {
    let record = crate::mira::activity::record::tool("tool", title, "", outcome, false);
    let saved = sqlx::query(
        "UPDATE mira_tool_receipts t SET command_record=$4,read_only=t.read_only AND NOT $5
         FROM mira_runs r WHERE t.id=$1 AND t.tool='mira_wait' AND t.state='running'
             AND r.id=$2 AND t.run_id=r.id AND r.lease_token=$3
             AND r.state='running' AND NOT r.cancel_requested
             AND r.lease_expires_at>clock_timestamp()",
    )
    .bind(super::active_receipt()?)
    .bind(who.id())
    .bind(who.lease())
    .bind(record)
    .bind(took_answers)
    .execute(db)
    .await?;
    if saved.rows_affected() != 1 {
        return Err(Error::conflict("This wait no longer owns its receipt."));
    }
    Ok(())
}

/// Names a span of seconds as minutes and seconds.
///
/// @param seconds The span.
/// @returns For example `45 s`, `4 min` or `2 min 30 s`.
fn span(seconds: u64) -> String {
    match (seconds / 60, seconds % 60) {
        (0, rest) => format!("{rest} s"),
        (minutes, 0) => format!("{minutes} min"),
        (minutes, rest) => format!("{minutes} min {rest} s"),
    }
}

/// Joins names as a sentence lists them.
///
/// @param names One or more names.
/// @returns For example `A`, `A and B` or `A, B and C`.
fn spoken_list(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

// Filter busy conversations before taking a batch and recheck under the
// conversation lock in case another turn or operator message arrived.
macro_rules! idle {
    () => {
        "pc.depth=0 AND pc.deleted_at IS NULL AND pc.archived_at IS NULL
         AND NOT EXISTS(SELECT 1 FROM mira_runs WHERE owner=pc.owner AND conversation_id=pc.id
             AND state IN ('queued','running'))
         AND NOT EXISTS(SELECT 1 FROM mira_chat_inputs WHERE owner=pc.owner AND conversation_id=pc.id
             AND state IN ('pending','sending'))
         AND NOT EXISTS(SELECT 1 FROM mira_addressees WHERE owner=pc.owner AND conversation_id=pc.id
             AND state='pending')"
    };
}

/// Gives a conversation that is not working the answer of one assignment it gave, as a
/// message from whoever worked on it to whoever asked. The message becomes the next turn.
/// A conversation that is working takes its answers with mira_wait, or here once it stops.
///
/// @param pool Database the runs are recorded in.
pub(super) async fn report(pool: &PgPool) -> Result<(), Error> {
    let due = sqlx::query_as::<_, (String, Uuid)>(
        concat!("SELECT DISTINCT pc.owner,pc.id FROM mira_conversations c
         JOIN mira_runs p ON p.id=c.parent_run_id AND p.owner=c.owner
         JOIN mira_conversations pc ON pc.id=p.conversation_id AND pc.owner=p.owner
         WHERE c.parent_run_id IS NOT NULL AND c.reported_at IS NULL AND c.deleted_at IS NULL
             AND c.archived_at IS NULL AND ",idle!(),"
             AND ", live_parent!(), " AND p.state IN ('completed','failed','needs_attention')
             AND NOT EXISTS(SELECT 1 FROM mira_runs x WHERE x.conversation_id=c.id
                 AND x.owner=c.owner AND x.state IN ('queued','running'))
         ORDER BY pc.id LIMIT 20"),
    )
    .fetch_all(pool)
    .await?;
    for (owner, chat) in due {
        let mut tx = pool.begin().await?;
        let locked = sqlx::query(
            "SELECT id FROM mira_conversations WHERE id=$1 AND owner=$2 FOR UPDATE SKIP LOCKED",
        )
        .bind(chat)
        .bind(&owner)
        .fetch_optional(&mut *tx)
        .await?;
        if locked.is_none() || !sqlx::query_scalar::<_, bool>(concat!(
            "SELECT EXISTS(SELECT 1 FROM mira_conversations pc WHERE pc.owner=$1 AND pc.id=$2 AND ",
            idle!(), ")"
        ))
        .bind(&owner)
        .bind(chat)
        .fetch_one(&mut *tx)
        .await? {
            tx.commit().await?;
            continue;
        }
        let Some(done) = collect(&mut tx, &owner, chat, 1, REPORTS).await?.pop() else {
            tx.commit().await?;
            continue;
        };
        let more = sqlx::query_scalar::<_, bool>(concat!(
            "SELECT EXISTS(SELECT 1 FROM mira_conversations c
                 JOIN mira_runs p ON p.id=c.parent_run_id AND p.owner=c.owner
                 WHERE c.owner=$1 AND p.conversation_id=$2 AND c.reported_at IS NULL
                     AND ",
            live_parent!(),
            "
                     AND c.archived_at IS NULL AND c.deleted_at IS NULL)"
        ))
        .bind(&owner)
        .bind(chat)
        .fetch_one(&mut *tx)
        .await?;
        let r = &done.report;
        let mut text = if r.state == "completed" {
            format!(
                "@{} My answer to the assignment you gave me ({}):\n\n{}",
                done.addressee, done.excerpt, r.reply
            )
        } else {
            let reason = r
                .message
                .as_deref()
                .map(|message| format!(" {message}"))
                .unwrap_or_default();
            format!(
                "@{} I did not finish the assignment you gave me ({}): its run is {}.{reason}",
                done.addressee,
                done.excerpt,
                r.state.replace('_', " ")
            )
        };
        if r.truncated {
            text.push_str(&format!(
                "\n\nThe answer is cut short here. All of it is in conversation {}.",
                r.conversation_id
            ));
        }
        if more {
            text.push_str(
                "\n\nMore delegated work is outstanding: mira_wait gives its answers.",
            );
        }
        // The answer is not the operator's: the turn it starts works within the
        // assignment's permissions.
        let ceiling = Some(r.conversation_id);
        steering::pass(&mut tx, &owner, chat, done.asker, &text, &r.agent, ceiling)
            .await?;
        tx.commit().await?;
    }
    Ok(())
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AgentProfile {
    /// The agent to update. Leave out to create one.
    id: Option<Uuid>,
    /// The version being replaced. Required with `id`.
    #[schemars(range(min = 1))]
    version: Option<i32>,
    /// A single word the agent is addressed by, such as `Researcher`.
    #[schemars(length(min = 1, max = 32))]
    name: String,
    /// One line on what the agent is for.
    #[schemars(length(min = 1, max = 200))]
    role: String,
    /// How the agent works, added to Mira's own instructions.
    #[schemars(length(min = 1, max = 8000))]
    instructions: String,
    /// The model the agent runs on. Leave out to use the conversation's or the default.
    model: Option<String>,
    /// The thinking level for that model.
    effort: Option<String>,
    /// The model the agent's work moves to when its model cannot run it, as a list of one.
    /// Leave out or empty to use the fallback model in Mira's settings.
    #[serde(default, rename = "fallbackModels")]
    fallback_models: Fallbacks,
    /// Whether an assignment Mira delegates to the agent may change tasks, appointments
    /// and reports. Leave out to let it only read.
    #[serde(default)]
    changes: bool,
    /// Whether an assignment Mira delegates to the agent may edit in the code workspace
    /// Mira has open. Leave out to keep it out of the workspace.
    #[serde(default)]
    code: bool,
    /// A short title shown with the agent's name, such as `Team lead`.
    #[schemars(length(min = 1, max = 40))]
    title: Option<String>,
    /// The colour of the agent's picture. Leave out for the automatic one.
    color: Option<Color>,
    /// The symbol on the agent's picture. Leave out for the automatic one.
    icon: Option<Icon>,
}

/// The colour of an agent's picture.
#[derive(Clone, Copy, Deserialize, serde::Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum Color {
    Red,
    Amber,
    Yellow,
    Lime,
    Green,
    Teal,
    Sky,
    Indigo,
    Purple,
    Pink,
}

/// The symbol on an agent's picture.
#[derive(Clone, Copy, Deserialize, serde::Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Icon {
    Bot,
    Sparkles,
    Hammer,
    Search,
    ShieldCheck,
    PenLine,
    FlaskConical,
    Compass,
    Rocket,
    Brain,
}

/// The stored name of a picture's colour or icon.
fn stored<T: serde::Serialize>(choice: Option<T>) -> Option<String> {
    choice
        .and_then(|choice| serde_json::to_value(choice).ok())
        .and_then(|value| value.as_str().map(str::to_owned))
}

/// An agent's title: none when blank, otherwise one line of at most 40 characters.
fn title(value: Option<&str>) -> Result<Option<&str>, Error> {
    match value.map(str::trim) {
        None | Some("") => Ok(None),
        Some(value) if value.chars().any(char::is_control) => {
            Err(Error::bad("An agent's title is one line."))
        }
        Some(value) => bounded(value, 1, 40).map(Some),
    }
}

#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Agent {
    id: Uuid,
    name: String,
    /// A short title shown with the name.
    title: Option<String>,
    role: String,
    /// The colour of the agent's picture. None is the automatic one.
    color: Option<Color>,
    /// The symbol on the agent's picture. None is the automatic one.
    icon: Option<Icon>,
    changes: bool,
    code: bool,
    model: Option<String>,
    effort: Option<String>,
    /// The model the agent's work falls back to, as a list of one. Empty uses the
    /// fallback model in Mira's settings.
    fallback_models: Fallbacks,
    version: i32,
    updated_at: String,
}

/// An agent as its editor needs it. The instructions are the operator's own text, so only
/// the operator reads them back, or a machine account they granted Read agent
/// instructions. No tool of Mira's own runs reads them.
#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Profile {
    id: Uuid,
    name: String,
    title: Option<String>,
    role: String,
    color: Option<Color>,
    icon: Option<Icon>,
    instructions: String,
    model: Option<String>,
    effort: Option<String>,
    /// The model the agent's work falls back to, as a list of one. Empty uses the
    /// fallback model in Mira's settings.
    fallback_models: Fallbacks,
    changes: bool,
    code: bool,
    version: i32,
}

/// What a run needs from the agent its conversation is given.
#[derive(Clone)]
pub(in crate::mira) struct Persona {
    pub name: String,
    pub instructions: String,
    /// Whether a delegated assignment may change things.
    pub changes: bool,
    /// Whether a delegated assignment may edit in the asking run's code workspace.
    pub code: bool,
}

fn handle(name: &str) -> Result<&str, Error> {
    let name = bounded(name, 1, 32)?;
    if !name
        .chars()
        .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
        || !name.chars().next().is_some_and(char::is_alphanumeric)
        || name.eq_ignore_ascii_case("mira")
        || name.eq_ignore_ascii_case("all")
        || name.eq_ignore_ascii_case(HELPER)
    {
        return Err(Error::bad(
            "An agent's name is one word of letters, digits, hyphens or underscores, and cannot be Mira, All or Helper.",
        ));
    }
    Ok(name)
}

fn chosen(value: &Value) -> Option<Uuid> {
    value["agent"]
        .as_str()
        .and_then(|id| Uuid::parse_str(id).ok())
}

/// One addressee of a message, with the model its turn runs on. No agent is Mira herself.
#[derive(Clone)]
pub(in crate::mira) struct Mention {
    pub agent: Option<Uuid>,
    model: Option<String>,
    effort: Option<String>,
}
impl Mention {
    /// Give a turn to this addressee, on its model when it has one.
    ///
    /// @param settings The turn's settings, changed in place.
    pub(in crate::mira) fn apply(&self, settings: &mut Value) {
        settings["agent"] = json!(self.agent);
        if self.model.is_some() {
            settings["model"] = json!(self.model);
            settings["effort"] = json!(self.effort);
            settings["serviceTier"] = Value::Null;
        }
    }
}

/// How many addressees one message can have.
const ADDRESSED: usize = 8;

/// The names a message addresses: every `@word` in its text as GitHub-flavoured Markdown
/// reads it, so not in code, HTML or a link's address, that opens the message or follows
/// white space, an opening bracket or an emphasis marker, lower-cased, in order and once
/// each. The chat composer marks the names it finds the same way.
fn names(text: &str) -> indexmap::IndexSet<String> {
    use markdown::mdast::{Node, Text};
    let mut found = indexmap::IndexSet::new();
    if !text.contains('@') {
        return found;
    }
    let options = markdown::ParseOptions {
        gfm_strikethrough_single_tilde: false,
        ..markdown::ParseOptions::gfm()
    };
    // Only MDX, which this does not read, can fail to parse.
    let Ok(tree) = markdown::to_mdast(text, &options) else {
        return found;
    };
    let mut pending = vec![&tree];
    while let Some(node) = pending.pop() {
        if let Node::Text(Text {
            position: Some(span),
            ..
        }) = node
            && let Some(prose) = text.get(span.start.offset..span.end.offset)
        {
            for (at, _) in prose.match_indices('@') {
                // What comes before decides, even when it is the markup that opens the text.
                let before = text[..span.start.offset + at].chars().next_back();
                if !before.is_none_or(|b| {
                    b.is_whitespace() || matches!(b, '(' | '[' | '{' | '*' | '~')
                }) {
                    continue;
                }
                let name: String = prose[at + 1..]
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
                    .collect();
                if !name.is_empty() && name.chars().count() <= 32 {
                    found.insert(name.to_lowercase());
                }
            }
        }
        if let Some(children) = node.children() {
            pending.extend(children.iter().rev());
        }
    }
    found
}

/// Everyone who can answer a thread, in the order used by @all. A missing
/// leader defaults to Mira. Read membership and model choices in one snapshot.
async fn voices(
    db: &mut PgConnection,
    owner: &str,
    chat: Uuid,
) -> Result<Vec<(String, Mention)>, Error> {
    let rows = sqlx::query_as::<_, (Option<Uuid>, String, Option<String>, Option<String>)>(
        "WITH leader AS (
            SELECT c.channel_id,a.id,coalesce(lower(a.name),'mira') AS name,a.model,a.effort
            FROM mira_conversations c LEFT JOIN mira_agents a
                ON a.owner=c.owner AND a.id::text=c.settings->>'agent'
            WHERE c.owner=$1 AND c.id=$2 AND c.channel_id IS NOT NULL
        )
        SELECT id,name,model,effort FROM (
            SELECT id,name,model,effort,true AS first FROM leader
            UNION ALL
            SELECT a.id,lower(a.name),a.model,a.effort,false
            FROM leader l JOIN mira_channel_members m ON m.channel_id=l.channel_id
            JOIN mira_agents a ON a.id=m.agent_id AND a.owner=$1
            WHERE a.id IS DISTINCT FROM l.id
        ) voices ORDER BY first DESC,name,id",
    )
    .bind(owner)
    .bind(chat)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(agent, name, model, effort)| {
            (
                name,
                Mention {
                    agent,
                    model,
                    effort,
                },
            )
        })
        .collect())
}

/// Everyone a message addresses in a channel's thread, in the order it names them: its
/// leader and members by `@Name`, Mira by `@Mira` when she leads, and all of them by
/// `@all`. A name that matches none of them is ordinary text, and so is every name
/// outside a channel, where a conversation belongs to one agent.
///
/// @param db Database to read the agents from.
/// @param owner Owner of the conversation.
/// @param chat The conversation, which decides who `@all` is.
/// @param text The message.
pub(in crate::mira) async fn mentioned(
    db: &mut PgConnection,
    owner: &str,
    chat: Uuid,
    text: &str,
) -> Result<Vec<Mention>, Error> {
    let names = names(text);
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let voices = voices(db, owner, chat).await?;
    let mut found: Vec<Mention> = Vec::new();
    for name in names {
        for (handle, voice) in &voices {
            if (name == "all" || name == *handle)
                && !found.iter().any(|entry| entry.agent == voice.agent)
            {
                found.push(voice.clone());
                if found.len() == ADDRESSED {
                    return Ok(found);
                }
            }
        }
    }
    Ok(found)
}

/// One addressee by its agent, for a turn that was queued for it. An agent deleted
/// since gives none.
///
/// @param db Database to read the agent from.
/// @param owner Owner of the conversation.
/// @param agent The agent, or none for Mira.
pub(in crate::mira) async fn addressee(
    db: &mut PgConnection,
    owner: &str,
    agent: Option<Uuid>,
) -> Result<Option<Mention>, Error> {
    let Some(id) = agent else {
        return Ok(Some(Mention {
            agent: None,
            model: None,
            effort: None,
        }));
    };
    Ok(sqlx::query_as::<_, (Option<String>, Option<String>)>(
        "SELECT model,effort FROM mira_agents WHERE owner=$1 AND id=$2",
    )
    .bind(owner)
    .bind(id)
    .fetch_optional(db)
    .await?
    .map(|(model, effort)| Mention {
        agent,
        model,
        effort,
    }))
}

/// The agent a message opens by addressing, and no other it names.
///
/// @param db Database to read the agent from.
/// @param owner Owner of the conversation.
/// @param text The message.
pub(in crate::mira) async fn named(
    db: &mut PgConnection,
    owner: &str,
    text: &str,
) -> Result<Option<Mention>, Error> {
    let Some(rest) = text.trim_start().strip_prefix('@') else {
        return Ok(None);
    };
    let name: String = rest
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if name.is_empty() || name.chars().count() > 32 {
        return Ok(None);
    }
    if name.eq_ignore_ascii_case("mira") {
        return Ok(Some(Mention {
            agent: None,
            model: None,
            effort: None,
        }));
    }
    Ok(sqlx::query_as::<_, (Uuid, Option<String>, Option<String>)>(
        "SELECT id,model,effort FROM mira_agents WHERE owner=$1 AND lower(name)=lower($2)",
    )
    .bind(owner)
    .bind(name)
    .fetch_optional(db)
    .await?
    .map(|(id, model, effort)| Mention {
        agent: Some(id),
        model,
        effort,
    }))
}

/// The agent a run's settings name. A deleted agent gives none, and the run is Mira's own.
///
/// @param db Database to read the agent from.
/// @param owner Owner of the run.
/// @param settings The run's settings.
pub(in crate::mira) async fn persona(
    db: &mut PgConnection,
    owner: &str,
    settings: &Value,
) -> Result<Option<Persona>, Error> {
    let Some(id) = chosen(settings) else {
        return Ok(None);
    };
    Ok(sqlx::query_as::<_, (String, String, bool, bool)>(
        "SELECT name,instructions,may_change,may_edit_code FROM mira_agents WHERE owner=$1 AND id=$2",
    )
    .bind(owner)
    .bind(id)
    .fetch_optional(db)
    .await?
    .map(|(name, instructions, changes, code)| Persona {
        name,
        instructions,
        changes,
        code,
    }))
}

/// Narrows the agent of a delegated conversation to what every agent whose assignment led
/// to it may do. Work a helper or a read-only agent passed on changes nothing, and work
/// that passed through an agent that may not edit code edits none, whoever does it.
///
/// @param db Database to read the delegation from.
/// @param owner Owner of the conversation.
/// @param conversation The conversation the run works in.
/// @param persona The conversation's agent, narrowed in place.
pub(in crate::mira) async fn ceiling(
    db: &mut PgConnection,
    owner: &str,
    conversation: Uuid,
    persona: &mut Option<Persona>,
) -> Result<(), Error> {
    let Some(agent) = persona else {
        return Ok(());
    };
    let (changes, code) = sqlx::query_as::<_, (bool, bool)>(
        "WITH RECURSIVE chain AS (
            SELECT c.owner,c.parent_run_id,c.settings,0 AS level FROM mira_conversations c
            WHERE c.id=$2 AND c.owner=$1
            UNION ALL
            SELECT pc.owner,pc.parent_run_id,pc.settings,chain.level+1 FROM chain
            JOIN mira_runs p ON p.id=chain.parent_run_id AND p.owner=chain.owner
            JOIN mira_conversations pc ON pc.id=p.conversation_id AND pc.owner=p.owner
            WHERE chain.level<3)
         SELECT NOT EXISTS(SELECT 1 FROM chain WHERE level>0 AND parent_run_id IS NOT NULL
                AND NOT EXISTS(SELECT 1 FROM mira_agents g WHERE g.owner=chain.owner
                    AND g.id::text=chain.settings->>'agent' AND g.may_change)),
             NOT EXISTS(SELECT 1 FROM chain WHERE level>0 AND parent_run_id IS NOT NULL
                AND NOT EXISTS(SELECT 1 FROM mira_agents g WHERE g.owner=chain.owner
                    AND g.id::text=chain.settings->>'agent' AND g.may_edit_code))",
    )
    .bind(owner)
    .bind(conversation)
    .fetch_one(db)
    .await?;
    agent.changes &= changes;
    agent.code &= code;
    Ok(())
}

/// Gives a new run its agent's model and thinking level when the conversation chose
/// neither. A conversation that chose either keeps its own pair.
///
/// @param db Database to read the agent from.
/// @param owner Owner of the conversation.
/// @param settings The conversation's settings, changed in place.
pub(super) async fn defaults(
    db: &mut PgConnection,
    owner: &str,
    settings: &mut Value,
) -> Result<(), Error> {
    let Some(id) = chosen(settings) else {
        return Ok(());
    };
    if !settings["model"].is_null() || !settings["effort"].is_null() {
        return Ok(());
    }
    let found = sqlx::query_as::<_, (Option<String>, Option<String>)>(
        "SELECT model,effort FROM mira_agents WHERE owner=$1 AND id=$2",
    )
    .bind(owner)
    .bind(id)
    .fetch_optional(db)
    .await?;
    if let Some((Some(model), effort)) = found {
        settings["model"] = json!(model);
        settings["effort"] = json!(effort);
    }
    Ok(())
}

pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    match op {
        "mira_agents_list" => {
            let _: Empty = serde_json::from_value(input)?;
            // Only the signed-in dashboard provisions the operator's initial team.
            // Agent and machine reads must never create profiles.
            if !crate::is_external() {
                starters::ensure(pool, owner).await?;
            }
            let rows = sqlx::query_scalar::<_, sqlx::types::Json<Agent>>(
                r#"
                SELECT to_jsonb(a) FROM (
                    SELECT id,name,title,role,color,icon,may_change AS changes,
                        may_edit_code AS code,model,effort,fallback_models AS "fallbackModels",
                        version,updated_at::text AS "updatedAt"
                    FROM mira_agents WHERE owner=$1 ORDER BY lower(name)
                ) a"#,
            )
            .bind(owner)
            .fetch_all(pool)
            .await?;
            Ok(json!(rows.into_iter().map(|row| row.0).collect::<Vec<_>>()))
        }
        "mira_agents_assignments" => {
            let q: Record = serde_json::from_value(input)?;
            // The work the conversation gave, and what that work gave in turn, which nests
            // no more than three deep.
            let rows = sqlx::query_scalar::<_, sqlx::types::Json<Value>>(
                r#"
                WITH RECURSIVE tree AS (
                    SELECT c.id,p.conversation_id AS asked_in,c.depth,c.created_at,
                        c.id AS root
                    FROM mira_conversations c
                    JOIN mira_runs p ON p.id=c.parent_run_id AND p.owner=c.owner
                    WHERE c.owner=$1 AND p.conversation_id=$2 AND c.deleted_at IS NULL
                    UNION ALL
                    SELECT c.id,t.id,c.depth,c.created_at,t.root
                    FROM tree t
                    JOIN mira_runs p ON p.conversation_id=t.id AND p.owner=$1
                    JOIN mira_conversations c ON c.parent_run_id=p.id AND c.owner=$1
                        AND c.deleted_at IS NULL
                ),
                -- The newest assignments the conversation gave, each with all the work it
                -- gave in turn, up to about 100 in all.
                kept AS (
                    SELECT root FROM (
                        SELECT root,count(*) AS n,
                            sum(count(*)) OVER (ORDER BY root DESC) AS upto
                        FROM tree GROUP BY root
                    ) sizes WHERE upto-n<100
                )
                SELECT to_jsonb(s) FROM (
                    SELECT t.id AS "conversationId",t.asked_in AS "askedIn",t.depth,
                        coalesce(a.name,CASE WHEN r.settings->>'agent' IS NULL
                            THEN 'Helper' ELSE 'Former specialist' END) AS agent,
                        r.settings->>'agent' IS NULL AS helper,
                        CASE WHEN r.state<>'queued' THEN r.settings->>'model' END AS model,
                        left(u.content,4000) AS assignment,r.state,r.cancel_requested AS "cancelRequested",
                        m.content AS reply,m.parts,r.message,
                        t.created_at::text AS "createdAt",r.finished_at::text AS "finishedAt"
                    FROM tree t
                    JOIN kept ON kept.root=t.root
                    JOIN LATERAL (SELECT * FROM mira_runs r WHERE r.conversation_id=t.id
                        AND r.owner=$1 ORDER BY r.id DESC LIMIT 1) r ON true
                    JOIN mira_messages u ON u.id=r.user_message_id
                    JOIN mira_messages m ON m.id=r.assistant_message_id
                    LEFT JOIN mira_agents a ON a.owner=$1
                        AND a.id::text=r.settings->>'agent'
                    ORDER BY t.id DESC
                ) s"#,
            )
            .bind(owner)
            .bind(q.id)
            .fetch_all(pool)
            .await?;
            // The answer is what the asking run was given: without what the agent
            // said while working, then capped.
            let mut out = Vec::with_capacity(rows.len());
            for sqlx::types::Json(mut row) in rows {
                let parts = row["parts"].take();
                let reply = answer(row["reply"].as_str().unwrap_or_default(), &parts);
                row["reply"] = json!(reply.chars().take(ANSWER).collect::<String>());
                if let Some(fields) = row.as_object_mut() {
                    fields.remove("parts");
                }
                out.push(serde_json::from_value::<Assignment>(row)?);
            }
            Ok(json!(out))
        }
        "mira_agents_read" => {
            let q: Record = serde_json::from_value(input)?;
            let row = sqlx::query_scalar::<_, sqlx::types::Json<Profile>>(
                r#"SELECT to_jsonb(a) FROM (
                    SELECT id,name,title,role,color,icon,instructions,model,effort,
                        fallback_models AS "fallbackModels",
                        may_change AS changes,may_edit_code AS code,version
                    FROM mira_agents WHERE owner=$1 AND id=$2
                ) a"#,
            )
            .bind(owner)
            .bind(q.id)
            .fetch_optional(pool)
            .await?
            .ok_or_else(|| Error::missing("Agent not found."))?;
            Ok(json!(row.0))
        }
        "mira_agents_save" => {
            let q: AgentProfile = serde_json::from_value(input)?;
            let name = handle(&q.name)?;
            let role = bounded(&q.role, 1, 200)?;
            let instructions = bounded(&q.instructions, 1, 8000)?;
            let title = title(q.title.as_deref())?;
            let (color, icon) = (stored(q.color), stored(q.icon));
            if q.effort.is_some() && q.model.is_none() {
                return Err(Error::bad("Choose a model with the thinking level."));
            }
            let mut tx = pool.begin().await?;
            sqlx::query(
                "SELECT pg_advisory_xact_lock(hashtextextended('mira:agents:' || $1,0))",
            )
            .bind(owner)
            .execute(&mut *tx)
            .await?;
            // A model already saved stays valid to keep: the name, role and instructions
            // can be edited while Mira is disconnected or the model is unavailable.
            let saved = match q.id {
                Some(id) => sqlx::query_as::<_, (Option<String>, Option<String>, Value)>(
                    "SELECT model,effort,fallback_models FROM mira_agents WHERE owner=$1 AND id=$2",
                )
                .bind(owner)
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?,
                None => None,
            };
            let kept = saved.as_ref().is_some_and(|(model, effort, _)| {
                (model, effort) == (&q.model, &q.effort)
            });
            if q.model.is_some() && !kept {
                let pair = json!({"model":q.model,"effort":q.effort,"serviceTier":null});
                settings::validate(&mut tx, &serde_json::from_value(pair)?, true).await?;
            }
            let fallbacks: Option<Fallbacks> = saved
                .map(|(_, _, list)| serde_json::from_value(list).unwrap_or_default());
            q.fallback_models
                .validate(&mut tx, fallbacks.as_ref())
                .await?;
            let taken = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM mira_agents WHERE owner=$1
                     AND lower(name)=lower($2) AND id IS DISTINCT FROM $3)",
            )
            .bind(owner)
            .bind(name)
            .bind(q.id)
            .fetch_one(&mut *tx)
            .await?;
            if taken {
                return Err(Error::conflict("Another agent already has this name."));
            }
            let (id, event) = if let Some(id) = q.id {
                let version = q.version.ok_or_else(|| {
                    Error::bad("Give the version of the agent being updated.")
                })?;
                let changed = sqlx::query(
                    "UPDATE mira_agents SET name=$4,role=$5,instructions=$6,model=$7,effort=$8,
                         may_change=$9,may_edit_code=$10,title=$11,color=$12,icon=$13,
                         fallback_models=$14,version=version+1,updated_at=now()
                     WHERE id=$1 AND owner=$2 AND version=$3",
                )
                .bind(id)
                .bind(owner)
                .bind(version)
                .bind(name)
                .bind(role)
                .bind(instructions)
                .bind(&q.model)
                .bind(&q.effort)
                .bind(q.changes)
                .bind(q.code)
                .bind(title)
                .bind(&color)
                .bind(&icon)
                .bind(json!(q.fallback_models))
                .execute(&mut *tx)
                .await?;
                require_changed(changed.rows_affected())?;
                (id, "agent.updated")
            } else {
                let count = sqlx::query_scalar::<_, i64>(
                    "SELECT count(*) FROM mira_agents WHERE owner=$1",
                )
                .bind(owner)
                .fetch_one(&mut *tx)
                .await?;
                if count >= LIMIT {
                    return Err(Error::precondition(
                        "Delete an agent before adding another.",
                    ));
                }
                let id = Uuid::now_v7();
                sqlx::query(
                    "INSERT INTO mira_agents(id,owner,name,role,instructions,model,effort,may_change,
                         may_edit_code,title,color,icon,fallback_models)
                     VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
                )
                .bind(id)
                .bind(owner)
                .bind(name)
                .bind(role)
                .bind(instructions)
                .bind(&q.model)
                .bind(&q.effort)
                .bind(q.changes)
                .bind(q.code)
                .bind(title)
                .bind(&color)
                .bind(&icon)
                .bind(json!(q.fallback_models))
                .execute(&mut *tx)
                .await?;
                (id, "agent.created")
            };
            crate::event(&mut tx, owner, event, &id.to_string()).await?;
            tx.commit().await?;
            Ok(json!(Record { id }))
        }
        "mira_agents_delete" => {
            let q: Versioned = serde_json::from_value(input)?;
            let mut tx = pool.begin().await?;
            let changed = sqlx::query(
                "DELETE FROM mira_agents WHERE id=$1 AND owner=$2 AND version=$3",
            )
            .bind(q.id)
            .bind(owner)
            .bind(q.version)
            .execute(&mut *tx)
            .await?;
            require_changed(changed.rows_affected())?;
            crate::event(&mut tx, owner, "agent.deleted", &q.id.to_string()).await?;
            tx.commit().await?;
            Ok(Value::Null)
        }
        _ => Err(Error::missing("Unknown agent operation.")),
    }
}
