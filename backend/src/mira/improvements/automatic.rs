use super::*;
use crate::mira::authority::RunPrincipal;
use homelab_workspace::Plan;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum AttemptState {
    Queued,
    Checking,
    Publishing,
    Published,
    Failed,
    Cancelled,
    NeedsAttention,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Attempt {
    id: Uuid,
    state: AttemptState,
    message: Option<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Status<'a> {
    grant: Permission,
    policy: &'a Policy,
    attempt: Option<Attempt>,
}

const QUEUED: &str = "Queued for source verification and a fixed Main check. No check or publication has completed yet.";
#[derive(Serialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
enum Submitted {
    New {
        id: Uuid,
        #[schemars(extend("const"="queued"))]
        state: &'static str,
        #[schemars(extend("const"=QUEUED))]
        message: &'static str,
    },
    Existing {
        id: Uuid,
        state: AttemptState,
    },
}
pub(in crate::mira) fn output_schema(name: &str) -> Option<Value> {
    use crate::mcp::serialized_schema;
    Some(match name {
        "mira_improvement_status" => serialized_schema::<Status>(),
        "mira_improvement_submit" => serialized_schema::<Submitted>(),
        _ => return None,
    })
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct File {
    #[schemars(length(min = 1, max = 240))]
    path: String,
    #[serde(deserialize_with = "Option::deserialize")]
    before_sha256: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    content: Option<String>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Replacements {
    #[schemars(range(min = 1, max = 1))]
    version: u8,
    #[schemars(regex(pattern = r"^[a-f0-9]{40}$"))]
    commit: String,
    #[schemars(length(min = 1, max = 10))]
    files: Vec<File>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(in crate::mira) struct Request {
    #[schemars(regex(pattern = r"^[a-f0-9]{40}$"))]
    commit: String,
    /// Required except for operator-approved documentation.
    #[schemars(length(min = 1, max = 160))]
    title: Option<String>,
    /// Required except for operator-approved documentation.
    #[schemars(length(min = 1, max = 16000))]
    body: Option<String>,
    /// Required except for operator-approved documentation.
    plan: Option<Replacements>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::mira) struct Submission {
    pub(super) commit: String,
    pub(super) title: String,
    pub(super) body: String,
    plan: Replacements,
}

impl Request {
    async fn resolve(
        self,
        db: &mut PgConnection,
        owner: &str,
        run: Uuid,
        automation: Uuid,
    ) -> Result<Submission, Error> {
        let (scheduled, event, trigger) = sqlx::query_as::<_,(bool, Option<Uuid>,Option<String>)>(
            "SELECT coalesce(a.schedule->>'event'='documentation_approved',false),e.id,e.kind FROM mira_automations a
             LEFT JOIN mira_event_deliveries d ON d.automation_id=a.id AND d.run_id=$3
             LEFT JOIN mira_events e ON e.id=d.event_id AND e.owner=a.owner WHERE a.id=$1 AND a.owner=$2")
            .bind(automation).bind(owner).bind(run).fetch_one(&mut *db).await?;
        let Self {
            commit,
            title,
            body,
            plan,
        } = self;
        if scheduled || trigger.as_deref() == Some("documentation_approved") {
            if title.is_some() || body.is_some() || plan.is_some() {
                return Err(Error::bad(
                    "Submit just the current main commit for an approved Knowledge edit.",
                ));
            }
            let invalid = || {
                Error::conflict(
                    "The documentation approval is missing or no longer current.",
                )
            };
            let edit =
                knowledge::publication::current(db, owner, event.ok_or_else(invalid)?)
                    .await?
                    .ok_or_else(invalid)?;
            return Ok(Submission::documentation(commit, edit));
        }
        let (Some(title), Some(body), Some(plan)) = (title, body, plan) else {
            return Err(Error::bad(
                "Supply a complete title, body and plan for this improvement.",
            ));
        };
        Ok(Submission {
            commit,
            title,
            body,
            plan,
        })
    }
}

impl Submission {
    pub(super) fn documentation(
        commit: String,
        edit: knowledge::publication::Edit,
    ) -> Self {
        let path = edit.doc.path;
        Self {
            title: format!("docs(knowledge): update {path}"),
            body: format!(
                "Sync the reviewed Markdown for `{path}` from Knowledge. Check the proposed text against current operations before merging."
            ),
            plan: Replacements {
                version: 1,
                commit: commit.clone(),
                files: vec![File {
                    path: path.to_owned(),
                    before_sha256: Some(edit.doc.digest.clone()),
                    content: Some(edit.content),
                }],
            },
            commit,
        }
    }

    pub(super) fn checked(&self, id: Uuid) -> Result<(Vec<u8>, Plan), Error> {
        self.proposal(id).validate()?;
        let bytes = serde_json::to_vec(&self.plan)?;
        if bytes.len() > POLICY.maximum_plan_bytes
            || self.plan.files.len() > POLICY.maximum_files
            || self.plan.files.iter().any(|f| {
                f.before_sha256.is_none() && f.content.is_none()
                    || f.content
                        .as_ref()
                        .is_some_and(|s| s.len() > POLICY.maximum_file_bytes)
            })
        {
            return Err(Error::bad(
                "Choose at most ten complete text replacements within the improvement limits.",
            ));
        }
        let plan = Plan::parse(&bytes, &self.commit).map_err(Error::bad)?;
        Ok((bytes, plan))
    }
    pub(super) fn hash(&self) -> Result<String, Error> {
        turns::fingerprint(&(&self.commit, &self.title, &self.body, &self.plan))
    }
    pub(super) fn proposal(&self, id: Uuid) -> integration_records::code::Proposal {
        integration_records::code::Proposal {
            check_id: id,
            commit: self.commit.clone(),
            title: self.title.clone(),
            body: self.body.clone(),
        }
    }
    pub(super) fn needs_workflow_review(&self) -> bool {
        self.plan.files.iter().any(|f| {
            f.path.starts_with(".github/workflows/")
                || f.path.starts_with(".github/actions/")
        })
    }
}

async fn automation(db: &mut PgConnection, run: &RunPrincipal) -> Result<Uuid, Error> {
    sqlx::query_scalar("SELECT a.id FROM mira_runs r JOIN mira_automations a ON a.id=r.automation_id AND a.owner=r.owner
        WHERE r.id=$1 AND r.owner=$2 AND r.conversation_id=$3 AND r.lease_token=$4 AND r.state='running' AND r.lease_expires_at>clock_timestamp()
        AND NOT r.cancel_requested AND r.automation_kind='improvement' AND a.kind='improvement' AND a.deleted_at IS NULL")
        .bind(run.id()).bind(run.owner()).bind(run.chat()).bind(run.lease()).fetch_optional(db).await?.ok_or_else(||Error::forbidden("An active improvement automation is required."))
}
pub(in crate::mira) async fn status(
    pool: &PgPool,
    run: &RunPrincipal,
    input: Value,
) -> Result<Value, Error> {
    let _: Empty = serde_json::from_value(input)?;
    let mut db = pool.acquire().await?;
    let a = automation(&mut db, run).await?;
    let grant = read(&mut db, run.owner(), a, &Binding::load(run.owner())?).await?;
    let attempt:Option<sqlx::types::Json<Attempt>>=sqlx::query_scalar("SELECT jsonb_build_object('id',id,'state',state,'message',message) FROM mira_improvements WHERE owner=$1 AND run_id=$2")
        .bind(run.owner()).bind(run.id()).fetch_optional(&mut *db).await?;
    Ok(json!(Status {
        grant,
        policy: &POLICY,
        attempt: attempt.map(|row| row.0)
    }))
}

pub(in crate::mira) async fn submit(
    tx: &mut Tx<'_>,
    run: &RunPrincipal,
    input: Value,
) -> Result<Value, Error> {
    let request: Request = serde_json::from_value(input)?;
    let owner = run.owner();
    let a = automation(tx, run).await?;
    let proposal = request.resolve(tx, owner, run.id(), a).await?;
    let id = Uuid::now_v7();
    proposal.checked(id)?;
    let hash = proposal.hash()?;
    let content = json!(proposal);
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('mira:improvement:admission',0))",
    )
    .execute(&mut **tx)
    .await?;
    if let Some((old, state, same)) = sqlx::query_as::<_, (Uuid, sqlx::types::Json<AttemptState>, bool)>(
        "SELECT id,to_jsonb(state),content=$3 FROM mira_improvements WHERE owner=$1 AND run_id=$2",
    )
    .bind(owner)
    .bind(run.id())
    .bind(&content)
    .fetch_optional(&mut **tx)
    .await?
    {
        if !same {
            return Err(Error::conflict(
                "This run already submitted a different improvement.",
            ));
        }
        return Ok(json!(Submitted::Existing {id:old,state:state.0}));
    }
    if let Some(event) = sqlx::query_scalar::<_, Uuid>(
        "SELECT e.id FROM mira_events e JOIN mira_event_deliveries d ON d.event_id=e.id
         WHERE d.run_id=$1 AND e.owner=$2 AND e.kind='cloudflare_changed'",
    )
    .bind(run.id())
    .bind(owner)
    .fetch_optional(&mut **tx)
    .await?
    {
        let crate::ops::cloudflare::Review::Current(ranges) =
            crate::ops::cloudflare::current(tx, event).await?
        else {
            return Err(Error::conflict(
                "The Cloudflare check is stale or superseded.",
            ));
        };
        crate::ops::cloudflare::verify(
            &ranges,
            proposal.plan.files.iter().map(|f| {
                (
                    f.path.as_str(),
                    f.before_sha256.as_deref(),
                    f.content.as_deref(),
                )
            }),
        )?;
    }
    let binding = Binding::load(owner)?;
    let grant = read(tx, owner, a, &binding).await?;
    if !(grant.enabled && grant.current && grant.available) {
        return Err(Error::forbidden(
            "Automatic coding requires a current qualified coding permission.",
        ));
    }
    let stamps=sqlx::query_as::<_,(i32,i32,i32,i32)>("SELECT s.version,coalesce(u.version,1),d.version,h.version FROM mira_runs r
        JOIN mira_improvement_grants g ON g.automation_id=r.automation_id AND g.owner=r.owner AND r.created_at>=g.updated_at
        JOIN mira_switches s ON s.owner=r.owner AND s.key='automation:'||r.automation_id::text AND s.enabled
        JOIN mira_switches d ON d.owner=r.owner AND d.key='code:main' AND d.enabled
        JOIN mira_switches h ON h.owner=r.owner AND h.key='integration:github' AND h.enabled
        LEFT JOIN mira_switches u ON u.owner=r.owner AND u.key='autonomy'
        WHERE r.id=$1 AND r.owner=$2 AND coalesce(u.enabled,true) AND g.enabled AND g.version=$3 AND g.binding_hash=$4")
        .bind(run.id()).bind(owner).bind(grant.version).bind(&binding.hash).fetch_optional(&mut **tx).await?
        .ok_or_else(||Error::forbidden("The coding grant must predate this run and its controls must be enabled."))?;
    let (busy,used)=sqlx::query_as::<_,(bool,i64)>("SELECT EXISTS(SELECT FROM mira_improvements WHERE state IN ('queued','checking','publishing','needs_attention')),
        (SELECT count(*) FROM mira_improvements WHERE created_at>clock_timestamp()-interval '24 hours')").fetch_one(&mut **tx).await?;
    if busy || used >= POLICY.attempts_per_day as i64 {
        return Err(Error::precondition(
            "Review existing improvements; one active workflow and two attempts per rolling day are allowed.",
        ));
    }
    sqlx::query("INSERT INTO mira_improvements(id,owner,run_id,conversation_id,automation_id,grant_version,binding_hash,automation_control,autonomy_control,policy_version,code_control,github_control,content,content_hash)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)")
        .bind(id).bind(owner).bind(run.id()).bind(run.chat()).bind(a).bind(grant.version).bind(&binding.hash)
        .bind(stamps.0).bind(stamps.1).bind(POLICY.version).bind(stamps.2).bind(stamps.3)
        .bind(content).bind(hash).execute(&mut **tx).await?;
    crate::event(tx, owner, "improvement.submitted", &id.to_string()).await?;
    Ok(json!(Submitted::New {
        id,
        state: "queued",
        message: QUEUED
    }))
}
