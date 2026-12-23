//! The operator's ordered specialist flows. Only the owner can read or change
//! the briefs. A step names a profile, never an account, grant or credential.
use super::*;
use serde::Serialize;
use sqlx::{PgConnection, types::Json};

pub(super) const OPS: &[Operation] = &[
    Operation::operator::<Empty>(
        "mira_flows_available",
        "List selectable flows and their ordered agent IDs without private instructions. Call mira_agents_delegate with a saved flow and its version or supply a temporary sequence.",
    ),
    Operation::operator::<Empty>(
        "mira_flows_list",
        "List your specialist flows in display order.",
    ),
    Operation::operator::<Save>(
        "mira_flows_save",
        "Create or update a versioned sequence of work and review steps.",
    ),
    Operation::operator::<Versioned>(
        "mira_flows_delete",
        "Delete an unused version of a specialist flow.",
    ),
];

#[derive(Deserialize, Serialize, JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Kind {
    Work,
    Review,
}

#[derive(Deserialize, Serialize, JsonSchema, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Step {
    pub agent_id: Uuid,
    pub kind: Kind,
    /// Additional instructions for this step only, in the operator's language.
    #[schemars(length(max = 2000))]
    pub brief: String,
    /// Prefer another connected account for a review. Never grants access to tools.
    pub prefer_other: bool,
}

#[derive(Deserialize, Serialize, JsonSchema, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Flow {
    pub id: Uuid,
    pub version: i32,
    pub name: String,
    pub steps: Vec<Step>,
}

impl Flow {
    /// The lead can differ from the flow's work specialists. Check the
    /// identity responsible for submitting the finished edits as well.
    pub(super) fn check_submitter(&self, agent: Option<&str>) -> Result<(), Error> {
        if let Some(lead) = agent
            && self
                .steps
                .iter()
                .any(|s| s.kind == Kind::Review && s.agent_id.to_string() == lead)
        {
            return Err(Error::precondition(
                "Choose a lead who does not review this code change.",
            ));
        }
        Ok(())
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Save {
    id: Option<Uuid>,
    #[schemars(range(min = 1))]
    version: Option<i32>,
    #[schemars(length(min = 1, max = 64))]
    name: String,
    #[schemars(length(min = 2, max = 24))]
    steps: Vec<Step>,
}

impl Save {
    fn check(&mut self) -> Result<(), Error> {
        self.name = bounded(&self.name, 1, 64)?.to_owned();
        if self.name.chars().any(char::is_control) {
            return Err(Error::bad("Use one line for the flow name."));
        }
        if !(2..=24).contains(&self.steps.len()) || self.steps[0].kind != Kind::Work {
            return Err(Error::bad(
                "Start with a work step and add at least one more step.",
            ));
        }
        let mut author = None;
        let mut reviewed = false;
        for step in &mut self.steps {
            step.brief = bounded(&step.brief, 0, 2000)?.to_owned();
            match step.kind {
                Kind::Work => {
                    if step.prefer_other {
                        return Err(Error::bad(
                            "Only a review can request another provider.",
                        ));
                    }
                    author = Some(step.agent_id);
                }
                Kind::Review => {
                    if author == Some(step.agent_id) {
                        return Err(Error::bad(
                            "Choose a different specialist to check this work.",
                        ));
                    }
                    reviewed = true;
                }
            }
        }
        if reviewed && self.steps.last().is_some_and(|s| s.kind == Kind::Work) {
            return Err(Error::bad(
                "Finish with a review so the last changes are checked.",
            ));
        }
        Ok(())
    }
}

pub(super) async fn lock(db: &mut PgConnection, owner: &str) -> Result<(), Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('mira:agents:' || $1,0))")
        .bind(owner)
        .execute(db)
        .await?;
    Ok(())
}

/// Create a named recipe under the team lock. A missing starter or a name
/// collision must never silently substitute an operator's own specialist or flow.
pub(super) async fn starter(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    team: &std::collections::BTreeMap<&str, Uuid>,
    name: &str,
    steps: &[(&str, Kind, &str)],
) -> Result<Option<Versioned>, Error> {
    let mut recipe = Save {
        id: None,
        version: None,
        name: name.into(),
        steps: Vec::new(),
    };
    for &(member, kind, brief) in steps {
        let Some(&agent_id) = team.get(member) else {
            return Ok(None);
        };
        recipe.steps.push(Step {
            agent_id,
            kind,
            brief: brief.into(),
            prefer_other: kind == Kind::Review,
        });
    }
    recipe.check()?;
    let id = Uuid::now_v7();
    let version = sqlx::query_scalar::<_, i32>(
        "INSERT INTO mira_flows(id,owner,name,steps) VALUES($1,$2,$3,$4)
        ON CONFLICT(owner,lower(name)) DO NOTHING RETURNING version",
    )
    .bind(id)
    .bind(owner)
    .bind(recipe.name)
    .bind(Json(recipe.steps))
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(version) = version {
        crate::event_as(tx, owner, "system:agents", "flow.created", &id.to_string())
            .await?;
        return Ok(Some(Versioned { id, version }));
    }
    Ok(None)
}

/// Read one owned definition and protect the selection until the caller commits.
pub(super) async fn read(
    db: &mut PgConnection,
    owner: &str,
    id: Uuid,
) -> Result<Flow, Error> {
    Ok(sqlx::query_scalar::<_, Json<Flow>>(
        "SELECT to_jsonb(f)-'owner' FROM mira_flows f WHERE owner=$1 AND id=$2 FOR SHARE",
    )
    .bind(owner)
    .bind(id)
    .fetch_optional(db)
    .await?
    .ok_or_else(|| Error::conflict("The selected flow is no longer available."))?
    .0)
}

/// Use the exact approved revision and revalidate its specialists in the same transaction.
pub(super) async fn pinned(
    db: &mut PgConnection,
    owner: &str,
    pin: Versioned,
) -> Result<Flow, Error> {
    let flow = read(db, owner, pin.id).await?;
    if flow.version != pin.version {
        return Err(Error::conflict(
            "The selected flow changed. Review and select it again.",
        ));
    }
    participants(db, owner, &flow.steps).await?;
    Ok(flow)
}

pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    if matches!(op, "mira_flows_list" | "mira_flows_available") {
        let _: Empty = serde_json::from_value(input)?;
        if op == "mira_flows_list" && !crate::is_external() {
            agents::ensure(pool, owner).await?;
        }
        let rows=sqlx::query_scalar::<_,Json<Flow>>("SELECT to_jsonb(f)-'owner' FROM mira_flows f WHERE owner=$1 ORDER BY lower(name)")
            .bind(owner).fetch_all(pool).await?;
        if op == "mira_flows_available" {
            return Ok(json!(
                rows.into_iter()
                    .map(|row| Route::from(row.0))
                    .collect::<Vec<_>>()
            ));
        }
        return Ok(json!(rows));
    }
    let mut tx = pool.begin().await?;
    lock(&mut tx, owner).await?;
    let (result, action, id) = match op {
        "mira_flows_save" => {
            let mut q: Save = serde_json::from_value(input)?;
            q.check()?;
            let ids: Vec<_> = q.steps.iter().map(|s| s.agent_id).collect();
            participants(&mut tx, owner, &q.steps).await?;
            if sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM mira_flows WHERE owner=$1 AND lower(name)=lower($2) AND id IS DISTINCT FROM $3)")
                .bind(owner).bind(&q.name).bind(q.id).fetch_one(&mut *tx).await? {
                return Err(Error::conflict("A flow already uses this name."));
            }
            let (id, action) = match (q.id, q.version) {
                (Some(id), Some(version)) => {
                    if sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM mira_agents WHERE owner=$1 AND flow_id=$2 AND id<>$3)")
                        .bind(owner).bind(id).bind(ids[0]).fetch_one(&mut *tx).await? {
                        return Err(Error::conflict("Remove the specialist's default before changing the first step."));
                    }
                    let changed=sqlx::query("UPDATE mira_flows SET name=$4,steps=$5,version=version+1 WHERE owner=$1 AND id=$2 AND version=$3")
                        .bind(owner).bind(id).bind(version).bind(q.name).bind(Json(q.steps)).execute(&mut *tx).await?;
                    require_changed(changed.rows_affected())?;
                    (id, "flow.updated")
                }
                (None, None) => {
                    let id = Uuid::now_v7();
                    sqlx::query(
                        "INSERT INTO mira_flows(id,owner,name,steps) VALUES($1,$2,$3,$4)",
                    )
                    .bind(id)
                    .bind(owner)
                    .bind(q.name)
                    .bind(Json(q.steps))
                    .execute(&mut *tx)
                    .await?;
                    (id, "flow.created")
                }
                _ => {
                    return Err(Error::bad(
                        "Supply both the flow and its version to edit it.",
                    ));
                }
            };
            (json!(Record { id }), action, id)
        }
        "mira_flows_delete" => {
            let q: Versioned = serde_json::from_value(input)?;
            sqlx::query("SELECT id FROM mira_flows WHERE owner=$1 AND id=$2 FOR UPDATE")
                .bind(owner)
                .bind(q.id)
                .execute(&mut *tx)
                .await?;
            let used=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM mira_agents WHERE owner=$1 AND flow_id=$2)
                OR EXISTS(SELECT FROM mira_automations WHERE owner=$1 AND deleted_at IS NULL AND flow->>'id'=$2::uuid::text)
                OR EXISTS(SELECT FROM mira_conversations WHERE owner=$1 AND deleted_at IS NULL AND settings->>'flow'=$2::uuid::text)
                OR EXISTS(SELECT FROM mira_flow_runs WHERE owner=$1 AND flow_id=$2 AND state IN ('working','reviewing'))")
                .bind(owner).bind(q.id).fetch_one(&mut *tx).await?;
            if used {
                return Err(Error::conflict(
                    "This flow is still in use. Check agent defaults, automations, chats and active work.",
                ));
            }
            let changed = sqlx::query(
                "DELETE FROM mira_flows WHERE owner=$1 AND id=$2 AND version=$3",
            )
            .bind(owner)
            .bind(q.id)
            .bind(q.version)
            .execute(&mut *tx)
            .await?;
            require_changed(changed.rows_affected())?;
            (Value::Null, "flow.deleted", q.id)
        }
        _ => return Err(Error::missing("Unknown flow operation.")),
    };
    crate::event(&mut tx, owner, action, &id.to_string()).await?;
    tx.commit().await?;
    Ok(result)
}
mod context;
pub(in crate::mira) use context::{Context, FollowUp, Reference};
mod driver;
mod record;
pub(super) mod review;
mod work;
pub(in crate::mira) use driver::{coordinate, notify, verify_snapshot};
pub(super) use record::{Trace, publication, register};
pub(super) use work::prepare;

/// A one-off sequence is never installed on a profile. Leave required review
/// briefs empty to inherit the configured rules.
#[derive(Deserialize, JsonSchema, Clone)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Choice {
    Saved {
        id: Uuid,
        version: i32,
    },
    Temporary {
        #[schemars(length(min = 1, max = 64))]
        name: String,
        #[schemars(length(min = 2, max = 24))]
        steps: Vec<Step>,
    },
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Route {
    id: Uuid,
    name: String,
    version: i32,
    steps: Vec<Participant>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Participant {
    agent_id: Uuid,
    kind: Kind,
    prefer_other: bool,
}

impl From<Flow> for Route {
    fn from(value: Flow) -> Self {
        Self {
            id: value.id,
            name: value.name,
            version: value.version,
            steps: value
                .steps
                .into_iter()
                .map(|s| Participant {
                    agent_id: s.agent_id,
                    kind: s.kind,
                    prefer_other: s.prefer_other,
                })
                .collect(),
        }
    }
}

pub(super) async fn participants(
    db: &mut PgConnection,
    owner: &str,
    steps: &[Step],
) -> Result<(), Error> {
    let ids: Vec<_> = steps.iter().map(|s| s.agent_id).collect();
    let known = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM mira_agents WHERE owner=$1 AND id=ANY($2) FOR SHARE",
    )
    .bind(owner)
    .bind(&ids)
    .fetch_all(db)
    .await?;
    if ids.iter().any(|id| !known.contains(id)) {
        return Err(Error::conflict(
            "One of the specialists is no longer available.",
        ));
    }
    Ok(())
}

/// Explicit operator selection takes precedence on their own chat. An agent
/// selecting its own route cannot skip another specialist's required reviews.
pub(super) async fn select(
    db: &mut PgConnection,
    owner: &str,
    agent: Option<Uuid>,
    choice: Option<Choice>,
) -> Result<Option<Flow>, Error> {
    let mut flow = match choice {
        Some(Choice::Saved { id, version }) => {
            let flow = read(db, owner, id).await?;
            if flow.version != version {
                return Err(Error::conflict(
                    "The flow changed. Read the available flows again.",
                ));
            }
            flow
        }
        Some(Choice::Temporary { name, steps }) => {
            let mut draft = Save {
                id: None,
                version: None,
                name,
                steps,
            };
            draft.check()?;
            Flow {
                id: Uuid::now_v7(),
                version: 0,
                name: draft.name,
                steps: draft.steps,
            }
        }
        None => {
            let Some(agent) = agent else { return Ok(None) };
            let Some(Some(id)) = sqlx::query_scalar::<_, Option<Uuid>>(
                "SELECT flow_id FROM mira_agents WHERE owner=$1 AND id=$2 FOR SHARE",
            )
            .bind(owner)
            .bind(agent)
            .fetch_optional(&mut *db)
            .await?
            else {
                return Ok(None);
            };
            read(db, owner, id).await?
        }
    };
    if agent.is_some_and(|id| flow.steps[0].agent_id != id) {
        return Err(Error::bad(
            "Choose the first agent of the flow or leave the agent out.",
        ));
    }
    participants(db, owner, &flow.steps).await?;
    let ids: Vec<_> = flow
        .steps
        .iter()
        .filter(|s| s.kind == Kind::Work)
        .map(|s| s.agent_id)
        .collect();
    let defaults=sqlx::query_scalar::<_,Json<Flow>>("SELECT to_jsonb(f)-'owner' FROM mira_flows f JOIN mira_agents a ON a.owner=f.owner AND f.id=a.flow_id WHERE a.owner=$1 AND a.id=ANY($2) AND f.id<>$3 FOR SHARE OF f")
        .bind(owner).bind(ids).bind(flow.id).fetch_all(db).await?;
    for Json(policy) in defaults {
        require_reviews(&mut flow, &policy)?;
    }
    Ok(Some(flow))
}

/// A one-off handoff can name a required reviewer without knowing its private
/// brief. Bind the operator's exact instructions and provider preference on
/// the server. A supplied replacement, missing check or reordered chain cannot
/// satisfy the policy. Saved routes keep their versioned definition intact.
fn require_reviews(flow: &mut Flow, policy: &Flow) -> Result<(), Error> {
    let temporary = flow.version == 0;
    let start = flow
        .steps
        .iter()
        .rposition(|s| s.kind == Kind::Work)
        .map_or(0, |i| i + 1);
    let mut checks = flow.steps[start..].iter_mut();
    for rule in policy.steps.iter().filter(|s| s.kind == Kind::Review) {
        let Some(step) = checks.find(|step| {
            step.agent_id == rule.agent_id
                && (step.brief == rule.brief || (temporary && step.brief.is_empty()))
                && (temporary || !rule.prefer_other || step.prefer_other)
        }) else {
            return Err(Error::conflict(
                "This specialist needs its configured reviews. Use its default flow or include the required checks in order with empty briefs.",
            ));
        };
        if temporary {
            step.brief.clone_from(&rule.brief);
            step.prefer_other |= rule.prefer_other;
        }
    }
    Ok(())
}
