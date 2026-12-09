use super::*;
use sqlx::PgConnection;

/// Agents one owner can keep. Their names and roles are listed to the model that delegates.
const LIMIT: i64 = 24;

pub(super) const OPS: &[Operation] = &[
    Operation::new::<Empty>(
        "mira_agents_list",
        "List the specialist agents the operator has set up, by name and role.",
        "mira:runs:read",
    ),
    Operation::operator::<Record>(
        "mira_agents_read",
        "Read a specialist agent with its instructions.",
    ),
    Operation::operator::<AgentProfile>(
        "mira_agents_save",
        "Create a specialist agent, or update a particular version of one.",
    ),
    Operation::operator::<Versioned>(
        "mira_agents_delete",
        "Delete a particular version of a specialist agent.",
    ),
];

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
}

#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Agent {
    id: Uuid,
    name: String,
    role: String,
    model: Option<String>,
    effort: Option<String>,
    version: i32,
    updated_at: String,
}

/// An agent as its editor needs it. The instructions are the operator's own text, so only
/// the operator reads them back.
#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Profile {
    id: Uuid,
    name: String,
    role: String,
    instructions: String,
    model: Option<String>,
    effort: Option<String>,
    version: i32,
}

/// What a run needs from the agent its conversation is given.
pub(in crate::mira) struct Persona {
    pub name: String,
    pub instructions: String,
}

fn handle(name: &str) -> Result<&str, Error> {
    let name = bounded(name, 1, 32)?;
    if !name
        .chars()
        .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
        || !name.chars().next().is_some_and(char::is_alphanumeric)
        || name.eq_ignore_ascii_case("mira")
    {
        return Err(Error::bad(
            "An agent's name is one word of letters, digits, hyphens or underscores, and cannot be Mira.",
        ));
    }
    Ok(name)
}

fn chosen(value: &Value) -> Option<Uuid> {
    value["agent"]
        .as_str()
        .and_then(|id| Uuid::parse_str(id).ok())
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
    Ok(sqlx::query_as::<_, (String, String)>(
        "SELECT name,instructions FROM mira_agents WHERE owner=$1 AND id=$2",
    )
    .bind(owner)
    .bind(id)
    .fetch_optional(db)
    .await?
    .map(|(name, instructions)| Persona { name, instructions }))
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
                    SELECT id,name,role,model,effort,version,
                        updated_at::text AS "updatedAt"
                    FROM mira_agents WHERE owner=$1 ORDER BY lower(name)
                ) a"#,
            )
            .bind(owner)
            .fetch_all(pool)
            .await?;
            Ok(json!(rows.into_iter().map(|row| row.0).collect::<Vec<_>>()))
        }
        "mira_agents_read" => {
            let q: Record = serde_json::from_value(input)?;
            let row = sqlx::query_scalar::<_, sqlx::types::Json<Profile>>(
                "SELECT to_jsonb(a) FROM (
                    SELECT id,name,role,instructions,model,effort,version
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
                    "INSERT INTO mira_agents(id,owner,name,role,instructions,model,effort)
                     VALUES($1,$2,$3,$4,$5,$6,$7)",
                )
                .bind(id)
                .bind(owner)
                .bind(name)
                .bind(role)
                .bind(instructions)
                .bind(&q.model)
                .bind(&q.effort)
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
