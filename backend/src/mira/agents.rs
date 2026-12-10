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
        "List the assignments the runs of one conversation delegated to agents, with their answers.",
        "mira:conversations:read",
    ),
    Operation::operator::<Delegate>(
        "mira_agents_delegate",
        "Give one of the operator's specialist agents a bounded assignment and wait for its answer. The agent starts without this conversation, so state everything it needs. It can read, and an agent the operator lets change things can also create and update tasks, appointments and reports. An agent the operator lets edit code can work in the code workspace when you have opened it with mira_code_workspace_open before delegating. It cannot ask the operator, publish or send anything, so capture and publish its edits yourself. Find agents with mira_agents_list.",
    ),
    Operation::operator::<Pass>(
        "mira_agents_pass",
        "Give the next turn in this conversation to one of the operator's specialist agents, or back to Mira. The agent answers here, where the operator and the other agents read it, after your reply is finished; it sees the conversation. Use it to bring in the agent whose role fits, to ask one a question, or to answer the agent that asked you. Find agents with mira_agents_list.",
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
/// @param pool Database the conversation lives in.
/// @param who The running turn that passes the conversation on.
/// @param input The agent and what is asked of it.
pub(super) async fn pass(
    pool: &PgPool,
    who: &authority::RunPrincipal,
    input: Value,
) -> Result<Value, Error> {
    let q: Pass = serde_json::from_value(input)?;
    let message = bounded(&q.message, 1, 16000)?;
    let owner = who.owner();
    let mut tx = pool.begin().await?;
    // The run's own agent, and the agent the conversation gives a message without a name.
    let (current, default) = sqlx::query_as::<_, (Option<String>, Option<String>)>(
        "SELECT (SELECT a.name FROM mira_agents a WHERE a.owner=r.owner AND a.id::text=r.settings->>'agent'),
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
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| Error::forbidden("This run can no longer pass its conversation on."))?;
    let sender = current.unwrap_or_else(|| "Mira".into());
    let wanted = q.agent.trim().trim_start_matches('@');
    let (agent, text) = if wanted.eq_ignore_ascii_case("mira") {
        if let Some(default) = default {
            return Err(Error::precondition(&format!(
                "This conversation belongs to the agent {default}, which answers messages without a name. Pass to {default} instead."
            )));
        }
        // Named like any addressee, so nothing the message opens with is read as one.
        ("Mira".to_owned(), format!("@Mira {message}"))
    } else {
        let name = sqlx::query_scalar::<_, String>(
            "SELECT name FROM mira_agents WHERE owner=$1 AND lower(name)=lower($2)",
        )
        .bind(owner)
        .bind(wanted)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| {
            Error::missing("No agent has this name. Read mira_agents_list.")
        })?;
        let text = format!("@{name} {message}");
        (name, text)
    };
    if agent == sender {
        return Err(Error::bad(
            "You are that agent. Answer in your reply instead.",
        ));
    }
    let waiting = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM mira_chat_inputs WHERE run_id=$1 AND handoff AND state IN ('pending','sending'))",
    )
    .bind(who.id())
    .fetch_one(&mut *tx)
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
    .fetch_one(&mut *tx)
    .await?;
    if passed >= PASSES {
        return Err(Error::precondition(
            "The agents have passed this request on as often as one request allows. Give the operator your answer now.",
        ));
    }
    steering::pass(&mut tx, owner, who.chat(), who.id(), &text, &sender).await?;
    tx.commit().await?;
    Ok(json!(Passed {
        agent,
        remaining: PASSES - passed - 1,
    }))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Delegate {
    /// The agent's name, as mira_agents_list gives it.
    #[schemars(length(min = 1, max = 32))]
    agent: String,
    /// What the agent should find out or produce, with the context it needs.
    #[schemars(length(min = 1, max = 16000))]
    assignment: String,
}

#[derive(serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Delegated {
    agent: String,
    /// The conversation the agent worked in.
    conversation_id: Uuid,
    /// How the agent's run ended: completed, failed, interrupted or needs_attention.
    state: String,
    /// The agent's final answer. Empty when the run did not complete.
    reply: String,
    /// Whether the answer was longer than what is returned here.
    truncated: bool,
    /// Why the run did not complete, when it says.
    message: Option<String>,
}

/// One delegated assignment as the conversation that asked shows it.
#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Assignment {
    /// The conversation the agent worked in.
    conversation_id: Uuid,
    agent: String,
    assignment: String,
    /// The state of the agent's run.
    state: String,
    reply: String,
    message: Option<String>,
    created_at: String,
}

/// Assignments one run may delegate.
const ASSIGNMENTS: i64 = 8;
/// How long an assignment may take before it is stopped.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(900);
/// Characters of the agent's answer returned to the run that asked.
const ANSWER: usize = 32_000;

/// Stops the agent's run when the run that asked stops waiting for it: on a timeout, a
/// lost lease, or when its own turn is dropped.
struct Recall {
    pool: PgPool,
    owner: String,
    run: Uuid,
    armed: bool,
}
impl Drop for Recall {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let (pool, owner, run) = (self.pool.clone(), self.owner.clone(), self.run);
        // The spawned task has no caller of its own, so it stops the run directly
        // instead of through the operation an operator or a run would call.
        tokio::spawn(async move {
            let stop = sqlx::query(
                "WITH stopped AS (
                    UPDATE mira_runs SET cancel_requested=true,
                        state=CASE WHEN state='queued' THEN 'interrupted' ELSE state END,
                        finished_at=CASE WHEN state='queued' THEN now() ELSE finished_at END,
                        message=CASE WHEN state='queued'
                            THEN 'The run that delegated this assignment stopped waiting.'
                            ELSE message END
                    WHERE id=$1 AND owner=$2 AND state IN ('queued','running')
                    RETURNING assistant_message_id,state)
                 UPDATE mira_messages m SET state='interrupted' FROM stopped s
                 WHERE m.id=s.assistant_message_id AND s.state='interrupted'",
            )
            .bind(run)
            .bind(&owner)
            .execute(&pool);
            if stop.await.is_err() {
                tracing::warn!("A delegated run could not be stopped");
            }
        });
    }
}

/// Ends the queued assignments whose asking run is gone. They can no longer be claimed,
/// and the run that would have stopped them may have ended with its process.
///
/// @param pool Database the runs are recorded in.
pub(super) async fn recall(pool: &PgPool) -> Result<(), Error> {
    sqlx::query(
        "WITH ended AS (
            UPDATE mira_runs r SET state='interrupted',cancel_requested=true,finished_at=now(),
                message='The run that delegated this assignment ended.'
            FROM mira_conversations c
            WHERE c.id=r.conversation_id AND c.owner=r.owner AND c.parent_run_id IS NOT NULL
                AND r.state='queued'
                AND NOT EXISTS(SELECT 1 FROM mira_runs p WHERE p.id=c.parent_run_id
                    AND p.state='running' AND NOT p.cancel_requested)
            RETURNING r.assistant_message_id)
         UPDATE mira_messages m SET state='interrupted' FROM ended e
         WHERE m.id=e.assistant_message_id",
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

/// Runs one assignment as an agent, in a conversation of its own, and waits for the answer.
///
/// @param pool Database the runs are recorded in.
/// @param who The run that delegates.
/// @param input The agent and its assignment.
/// @returns How the agent's run ended and what it answered.
pub(super) async fn delegate(
    pool: &PgPool,
    who: &authority::RunPrincipal,
    input: Value,
) -> Result<Value, Error> {
    let q: Delegate = serde_json::from_value(input)?;
    let assignment = bounded(&q.assignment, 1, 16000)?;
    let owner = who.owner();
    let mut tx = pool.begin().await?;
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('mira:delegate:' || $1,0))",
    )
    .bind(who.id().to_string())
    .execute(&mut *tx)
    .await?;
    let (agent, name, own_model) = sqlx::query_as::<_, (Uuid, String, Option<String>)>(
        "SELECT id,name,model FROM mira_agents WHERE owner=$1 AND lower(name)=lower($2)",
    )
    .bind(owner)
    .bind(q.agent.trim())
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| Error::missing("No agent has this name. Read mira_agents_list."))?;
    let given = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM mira_conversations WHERE owner=$1 AND parent_run_id=$2",
    )
    .bind(owner)
    .bind(who.id())
    .fetch_one(&mut *tx)
    .await?;
    if given >= ASSIGNMENTS {
        return Err(Error::precondition(
            "This run has delegated as much as one run may. Continue with what the agents returned.",
        ));
    }
    // The agent's conversation recalls no more than the run that asked: what that run
    // was queued with and what its conversation allows now, whichever is narrower.
    let (queued, current) = sqlx::query_as::<_, (Value, Value)>(
        "SELECT r.settings,c.settings FROM mira_runs r
         JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
         WHERE r.owner=$1 AND r.id=$2",
    )
    .bind(owner)
    .bind(who.id())
    .fetch_one(&mut *tx)
    .await?;
    let mut settings =
        json!({"model":null,"effort":null,"serviceTier":null,"agent":agent});
    // An agent without a model of its own works on the model and thinking level the
    // asking run runs on. One with its own model gets it, and its thinking level, when its
    // run starts.
    if own_model.is_none() {
        settings["model"] = queued["model"].clone();
        settings["effort"] = queued["effort"].clone();
    }
    for key in ["useMemory", "useHistory"] {
        if queued[key] == false || current[key] == false {
            settings[key] = json!(false);
        }
    }
    let chat = Uuid::now_v7();
    let title: String = assignment.chars().take(80).collect();
    sqlx::query(
        "INSERT INTO mira_conversations(id,owner,title,settings,parent_run_id)
         VALUES($1,$2,$3,$4,$5)",
    )
    .bind(chat)
    .bind(owner)
    .bind(format!("{name}: {}", title.trim()))
    .bind(settings)
    .bind(who.id())
    .execute(&mut *tx)
    .await?;
    let request = Uuid::now_v7();
    let hash = turns::fingerprint(&(chat, request, assignment))?;
    let run = turns::enqueue(
        &mut tx,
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
        },
    )
    .await?;
    tx.commit().await?;
    let mut recall = Recall {
        pool: pool.clone(),
        owner: owner.to_owned(),
        run,
        armed: true,
    };
    let started = tokio::time::Instant::now();
    let (state, message, reply) = loop {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let (state, message, content, parts) =
            sqlx::query_as::<_, (String, Option<String>, String, Value)>(
                "SELECT r.state,r.message,m.content,m.parts FROM mira_runs r
                 JOIN mira_messages m ON m.id=r.assistant_message_id WHERE r.id=$1",
            )
            .bind(run)
            .fetch_one(pool)
            .await?;
        if !matches!(state.as_str(), "queued" | "running") {
            break (state, message, answer(&content, &parts));
        }
        if started.elapsed() > PATIENCE {
            return Err(Error::precondition(
                "The agent did not finish in time and was stopped. Narrow the assignment.",
            ));
        }
        authority::RunPrincipal::check_lease(pool, who.id(), who.lease()).await?;
    };
    recall.armed = false;
    let completed = state == "completed";
    let answer: String = reply.chars().take(ANSWER).collect();
    Ok(json!(Delegated {
        agent: name,
        conversation_id: chat,
        truncated: completed && answer.len() < reply.len(),
        reply: if completed { answer } else { String::new() },
        state,
        message,
    }))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Empty {}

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
    Indigo,
    Sky,
    Teal,
    Green,
    Amber,
    Red,
    Pink,
    Purple,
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
    changes: bool,
    code: bool,
    version: i32,
}

/// What a run needs from the agent its conversation is given.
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
    {
        return Err(Error::bad(
            "An agent's name is one word of letters, digits, hyphens or underscores, and cannot be Mira or All.",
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
fn names(text: &str) -> Vec<String> {
    use markdown::mdast::{Node, Text};
    let options = markdown::ParseOptions {
        gfm_strikethrough_single_tilde: false,
        ..markdown::ParseOptions::gfm()
    };
    // Only MDX, which this does not read, can fail to parse.
    let Ok(tree) = markdown::to_mdast(text, &options) else {
        return Vec::new();
    };
    let mut found: Vec<String> = Vec::new();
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
                let lower = name.to_lowercase();
                if !name.is_empty()
                    && name.chars().count() <= 32
                    && !found.contains(&lower)
                {
                    found.push(lower);
                }
            }
        }
        if let Some(children) = node.children() {
            pending.extend(children.iter().rev());
        }
    }
    found
}

/// Who `@all` stands for in a conversation: its own responder first, then in a channel's
/// thread the channel's members, or elsewhere every agent that has answered in it, and
/// Mira when she is its responder or, outside a channel, has answered. None is Mira.
async fn everyone(
    db: &mut PgConnection,
    owner: &str,
    chat: Uuid,
) -> Result<Vec<Option<Uuid>>, Error> {
    // A conversation whose agent was deleted is Mira's again.
    let (own, answered) = sqlx::query_as::<_, (Option<Uuid>, bool)>(
        "SELECT (SELECT a.id FROM mira_agents a WHERE a.owner=c.owner
                     AND a.id::text=c.settings->>'agent'),
             c.channel_id IS NULL AND EXISTS(SELECT 1 FROM mira_runs r WHERE r.owner=c.owner
                 AND r.conversation_id=c.id AND r.manual AND r.settings->>'agent' IS NULL)
         FROM mira_conversations c WHERE c.owner=$1 AND c.id=$2",
    )
    .bind(owner)
    .bind(chat)
    .fetch_optional(&mut *db)
    .await?
    .unwrap_or((None, false));
    let agents: Vec<Uuid> = sqlx::query_scalar(
        "SELECT a.id FROM mira_agents a
         JOIN mira_conversations c ON c.owner=a.owner AND c.id=$2
         WHERE a.owner=$1 AND CASE WHEN c.channel_id IS NOT NULL
             THEN EXISTS(SELECT 1 FROM mira_channel_members m
                 WHERE m.channel_id=c.channel_id AND m.agent_id=a.id)
             ELSE EXISTS(SELECT 1 FROM mira_runs r WHERE r.owner=a.owner
                 AND r.conversation_id=$2 AND r.settings->>'agent'=a.id::text) END
         ORDER BY lower(a.name)",
    )
    .bind(owner)
    .bind(chat)
    .fetch_all(&mut *db)
    .await?;
    let mut all = vec![own];
    all.extend(agents.into_iter().filter(|id| Some(*id) != own).map(Some));
    if own.is_some() && answered {
        all.push(None);
    }
    Ok(all)
}

/// Everyone a message addresses, in the order it names them: agents by `@Name`, Mira
/// by `@Mira`, and the conversation's agents by `@all`. A name that matches nothing is
/// ordinary text.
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
    let agents = sqlx::query_as::<_, (Uuid, String, Option<String>, Option<String>)>(
        "SELECT id,lower(name),model,effort FROM mira_agents WHERE owner=$1",
    )
    .bind(owner)
    .fetch_all(&mut *db)
    .await?;
    let mut found: Vec<Mention> = Vec::new();
    for name in names {
        let ids: Vec<Option<Uuid>> = match name.as_str() {
            "mira" => vec![None],
            "all" => everyone(db, owner, chat).await?,
            _ => agents
                .iter()
                .filter(|agent| agent.1 == name)
                .map(|agent| Some(agent.0))
                .collect(),
        };
        for id in ids {
            if found.len() >= ADDRESSED || found.iter().any(|m| m.agent == id) {
                continue;
            }
            let agent = agents.iter().find(|agent| Some(agent.0) == id);
            found.push(Mention {
                agent: id,
                model: agent.and_then(|agent| agent.2.clone()),
                effort: agent.and_then(|agent| agent.3.clone()),
            });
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
            let rows = sqlx::query_scalar::<_, sqlx::types::Json<Agent>>(
                r#"
                SELECT to_jsonb(a) FROM (
                    SELECT id,name,title,role,color,icon,may_change AS changes,
                        may_edit_code AS code,model,effort,version,updated_at::text AS "updatedAt"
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
            let rows = sqlx::query_scalar::<_, sqlx::types::Json<Value>>(
                r#"
                SELECT to_jsonb(s) FROM (
                    SELECT c.id AS "conversationId",coalesce(a.name,'Agent') AS agent,
                        left(u.content,4000) AS assignment,r.state,
                        m.content AS reply,m.parts,r.message,
                        c.created_at::text AS "createdAt"
                    FROM mira_conversations c
                    JOIN mira_runs p ON p.id=c.parent_run_id AND p.owner=c.owner
                        AND p.conversation_id=$2
                    JOIN LATERAL (SELECT * FROM mira_runs r WHERE r.conversation_id=c.id
                        AND r.owner=c.owner ORDER BY r.id LIMIT 1) r ON true
                    JOIN mira_messages u ON u.id=r.user_message_id
                    JOIN mira_messages m ON m.id=r.assistant_message_id
                    LEFT JOIN mira_agents a ON a.owner=c.owner
                        AND a.id::text=c.settings->>'agent'
                    WHERE c.owner=$1 AND c.deleted_at IS NULL
                    ORDER BY c.id DESC LIMIT 50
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
                "SELECT to_jsonb(a) FROM (
                    SELECT id,name,title,role,color,icon,instructions,model,effort,
                        may_change AS changes,may_edit_code AS code,version
                    FROM mira_agents WHERE owner=$1 AND id=$2
                ) a",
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
            let kept = match q.id {
                Some(id) => sqlx::query_as::<_, (Option<String>, Option<String>)>(
                    "SELECT model,effort FROM mira_agents WHERE owner=$1 AND id=$2",
                )
                .bind(owner)
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?
                .is_some_and(|saved| saved == (q.model.clone(), q.effort.clone())),
                None => false,
            };
            if q.model.is_some() && !kept {
                let pair = json!({"model":q.model,"effort":q.effort,"serviceTier":null});
                settings::validate(&mut tx, &serde_json::from_value(pair)?, true).await?;
            }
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
                         version=version+1,updated_at=now()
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
                         may_edit_code,title,color,icon)
                     VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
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
