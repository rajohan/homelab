//! A GitHub write is single-dispatch. Uncertain commits, branches or PRs require explicit inspection.
use super::*;
use crate::mira::{automations, improvements, integration_records::code, turns::Tx};
use homelab_workspace::Plan;
use sqlx::{PgConnection, Row};

const REVIEW: &str = "Publication approval expired, access changed or the selected source is unavailable. Review this proposal again.";
const UNKNOWN: &str = "Publication was interrupted or could not be fully verified. Inspect GitHub; this attempt will not be sent again.";

pub(super) enum Observed<'a> {
    None,
    Tree(&'a str),
    Commit(&'a str),
    Pull(i32),
}
pub(super) struct Attempt {
    pub id: Uuid,
    pub token: Uuid,
    pub version: i32,
    pub draft: bool,
    pub authored: chrono::DateTime<chrono::Utc>,
    hash: String,
}
struct Selected {
    chat: Option<Uuid>,
    check_id: Uuid,
    content: Value,
    hash: String,
    version: Option<i32>,
    fresh: bool,
}
async fn eligible(db: &mut PgConnection, owner: &str, id: Uuid) -> Result<bool, Error> {
    let live:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM mira_code_publications p WHERE p.id=$1 AND p.owner=$2 AND (p.approval_run_id IS NULL OR EXISTS(
        SELECT FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner WHERE r.id=p.approval_run_id AND r.owner=p.owner
        AND r.conversation_id=p.conversation_id AND r.manual AND r.automation_id IS NULL AND NOT r.cancel_requested
        AND (r.approval_revoked_at IS NULL OR p.approved_at>r.approval_revoked_at) AND (r.state='completed' OR (r.state='running' AND r.lease_expires_at>clock_timestamp()))
        AND c.deleted_at IS NULL AND c.archived_at IS NULL AND NOT EXISTS(SELECT FROM mira_tasks t WHERE t.id=r.task_id AND t.owner=r.owner AND (t.deleted_at IS NOT NULL OR t.work_stopped_at>=r.created_at)))))")
        .bind(id).bind(owner).fetch_one(&mut *db).await?;
    Ok(live && improvements::code_action_allowed(db, owner, id, true).await?)
}
async fn reset(tx: &mut Tx<'_>, id: Uuid) -> Result<(), Error> {
    sqlx::query("UPDATE mira_code_publications SET state='draft',approval_run_id=NULL,approved_version=NULL,approved_by=NULL,approved_at=NULL,control_version=NULL,attempt_token=NULL,
        started_at=NULL,authored_at=NULL,message=$2,version=version+1,updated_at=now() WHERE id=$1 AND state IN ('queued','publishing') AND phase IS NULL")
        .bind(id).bind(REVIEW).execute(&mut **tx).await?;
    Ok(())
}
async fn selected(
    tx: &mut Tx<'_>,
    owner: &str,
    id: Uuid,
    state: &str,
    token: Option<Uuid>,
    hash: &str,
) -> Result<Option<Selected>, Error> {
    let row=sqlx::query("SELECT conversation_id,check_id,content,content_hash,control_version,coalesce(approved_at>clock_timestamp()-interval '15 minutes',false) AS fresh
        FROM mira_code_publications WHERE id=$1 AND owner=$2 AND state=$3 AND binding_hash=$5 AND attempt_token IS NOT DISTINCT FROM $4 FOR UPDATE")
        .bind(id).bind(owner).bind(state).bind(token).bind(hash).fetch_optional(&mut **tx).await?;
    row.map(|r| {
        Ok(Selected {
            chat: r.try_get("conversation_id")?,
            check_id: r.try_get::<Option<Uuid>, _>("check_id")?.ok_or_else(|| {
                Error::precondition(
                    "This historical publication no longer has its original code check.",
                )
            })?,
            content: r.try_get("content")?,
            hash: r.try_get("content_hash")?,
            version: r.try_get("control_version")?,
            fresh: r.try_get("fresh")?,
        })
    })
    .transpose()
}
impl Selected {
    async fn source(
        self,
        tx: &mut Tx<'_>,
        owner: &str,
    ) -> Result<(code::Proposal, Plan), Error> {
        code::approved_source(
            tx,
            owner,
            self.chat,
            self.content,
            &self.hash,
            self.check_id,
        )
        .await
    }
}
impl Attempt {
    async fn live(&self, tx: &mut Tx<'_>, p: &Provider) -> Result<Selected, Error> {
        automations::controls(tx, &p.owner).await?;
        let row = selected(
            tx,
            &p.owner,
            self.id,
            "publishing",
            Some(self.token),
            p.binding,
        )
        .await?
        .ok_or_else(paused)?;
        if !row.fresh
            || row.hash != self.hash
            || row.version != Some(self.version)
            || !eligible(tx, &p.owner, self.id).await?
            || integrations::send_permission(tx, &p.owner, "github", p.binding).await?
                != Some(self.version)
        {
            return Err(paused());
        }
        Ok(row)
    }
    pub(super) async fn guard(&self, pool: &PgPool, p: &Provider) -> Result<(), Error> {
        let mut tx = pool.begin().await?;
        self.live(&mut tx, p).await?;
        tx.commit().await?;
        Ok(())
    }
    /// Persist the phase before its POST. Revalidate the original attachment and checkout at every external mutation.
    pub(super) async fn sending(
        &self,
        pool: &PgPool,
        p: &Provider,
        phase: &str,
    ) -> Result<(), Error> {
        let mut tx = pool.begin().await?;
        let selected = self.live(&mut tx, p).await?;
        selected.source(&mut tx, &p.owner).await?;
        self.progress(&mut tx, p, phase, "sending", Observed::None)
            .await?;
        tx.commit().await?;
        Ok(())
    }
    async fn progress(
        &self,
        tx: &mut Tx<'_>,
        p: &Provider,
        phase: &str,
        state: &str,
        observation: Observed<'_>,
    ) -> Result<(), Error> {
        let (tree, commit, number) = match observation {
            Observed::None => (None, None, None),
            Observed::Tree(sha) => (Some(sha), None, None),
            Observed::Commit(sha) => (None, Some(sha), None),
            Observed::Pull(n) => (None, None, Some(n)),
        };
        let changed=sqlx::query("UPDATE mira_code_publications SET phase=$3,branch=$4,tree=coalesce($5,tree),commit=coalesce($6,commit),number=coalesce($7,number),version=version+1,updated_at=now()
            WHERE id=$1 AND owner=$8 AND attempt_token=$2 AND state='publishing'").bind(self.id).bind(self.token).bind(format!("{phase}:{state}"))
            .bind(inspection::branch(self.id)).bind(tree).bind(commit).bind(number).bind(&p.owner).execute(&mut **tx).await?;
        if changed.rows_affected() != 1 {
            return Err(paused());
        }
        Ok(())
    }
    pub(super) async fn confirmed(
        &self,
        pool: &PgPool,
        p: &Provider,
        phase: &str,
        observation: Observed<'_>,
    ) -> Result<(), Error> {
        let mut tx = pool.begin().await?;
        self.progress(&mut tx, p, phase, "confirmed", observation)
            .await?;
        tx.commit().await?;
        Ok(())
    }
    async fn finish(&self, pool: &PgPool, p: &Provider, ok: bool) -> Result<(), Error> {
        let mut tx = pool.begin().await?;
        let phase=sqlx::query_scalar::<_,Option<String>>("SELECT phase FROM mira_code_publications WHERE id=$1 AND owner=$2 AND attempt_token=$3 AND state IN ('publishing','needs_attention') FOR UPDATE")
            .bind(self.id).bind(&p.owner).bind(self.token).fetch_optional(&mut *tx).await?;
        if let Some(phase) = phase {
            if ok && phase.as_deref() == Some("pull_request:confirmed") {
                let message = if self.draft {
                    "Draft pull request created. GitHub checks and review are still required."
                } else {
                    "Pull request created for review. GitHub checks and required approvals still apply."
                };
                sqlx::query("UPDATE mira_code_publications SET state='published',message=$2,version=version+1,updated_at=now() WHERE id=$1")
                    .bind(self.id).bind(message).execute(&mut *tx).await?;
            } else if phase.is_none() {
                reset(&mut tx, self.id).await?;
            } else {
                sqlx::query("UPDATE mira_code_publications SET state='needs_attention',message=$2,version=version+1,updated_at=now() WHERE id=$1")
                .bind(self.id).bind(UNKNOWN).execute(&mut *tx).await?;
            }
        }
        tx.commit().await?;
        Ok(())
    }
}
pub(in crate::mira) async fn reconcile(
    pool: &PgPool,
    p: Option<&Provider>,
) -> Result<(), Error> {
    sqlx::query("UPDATE mira_code_publications SET state='needs_attention',message=$1,version=version+1,updated_at=now()
        WHERE id IN(SELECT id FROM mira_code_publications WHERE state='publishing' AND started_at<clock_timestamp()-interval '3 minutes' ORDER BY id LIMIT 50 FOR UPDATE SKIP LOCKED)")
        .bind(UNKNOWN).execute(pool).await?;
    let candidates=sqlx::query_as::<_,(Uuid,String)>("SELECT id,owner FROM mira_code_publications WHERE state='queued' ORDER BY id LIMIT 50").fetch_all(pool).await?;
    for (id, owner) in candidates {
        let mut tx = pool.begin().await?;
        automations::controls(&mut tx, &owner).await?;
        let row=sqlx::query_as::<_,(String,Option<i32>,bool)>("SELECT binding_hash,control_version,coalesce(approved_at>clock_timestamp()-interval '15 minutes',false) FROM mira_code_publications WHERE owner=$1 AND id=$2 AND state='queued' FOR UPDATE")
            .bind(&owner).bind(id).fetch_optional(&mut *tx).await?;
        if let Some((hash, version, fresh)) = row {
            let grant = if p.is_some_and(|p| p.owner == owner && p.binding == hash) {
                integrations::send_permission(&mut tx, &owner, "github", &hash).await?
            } else {
                None
            };
            if !fresh
                || grant.is_none()
                || grant != version
                || !eligible(&mut tx, &owner, id).await?
            {
                reset(&mut tx, id).await?;
            }
        }
        tx.commit().await?;
    }
    Ok(())
}
impl Provider {
    async fn claim(
        &self,
        pool: &PgPool,
    ) -> Result<Option<(Attempt, code::Proposal, Plan)>, Error> {
        let mut tx = pool.begin().await?;
        if !automations::try_controls(&mut tx, &self.owner).await? {
            return Ok(None);
        }
        sqlx::query(
            "SELECT pg_advisory_xact_lock(hashtextextended('mira:code:dispatch',0))",
        )
        .execute(&mut *tx)
        .await?;
        let Some(version) =
            integrations::send_permission(&mut tx, &self.owner, "github", self.binding)
                .await?
        else {
            return Ok(None);
        };
        let id=sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_code_publications WHERE owner=$1 AND binding_hash=$2 AND state='queued' AND control_version=$3 AND approved_at>clock_timestamp()-interval '15 minutes' AND NOT EXISTS(SELECT FROM mira_code_publications WHERE state='publishing') ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED")
            .bind(&self.owner).bind(self.binding).bind(version).fetch_optional(&mut *tx).await?;
        let Some(id) = id else {
            return Ok(None);
        };
        let row = selected(&mut tx, &self.owner, id, "queued", None, self.binding)
            .await?
            .ok_or_else(invalid)?;
        if !eligible(&mut tx, &self.owner, id).await? {
            reset(&mut tx, id).await?;
            tx.commit().await?;
            return Ok(None);
        }
        let hash = row.hash.clone();
        let (proposal, plan) = match row.source(&mut tx, &self.owner).await {
            Ok(pair) => pair,
            Err(_) => {
                reset(&mut tx, id).await?;
                tx.commit().await?;
                return Ok(None);
            }
        };
        let token = Uuid::now_v7();
        let (authored,draft):(chrono::DateTime<chrono::Utc>,bool)=sqlx::query_as("UPDATE mira_code_publications SET state='publishing',attempt_token=$2,started_at=clock_timestamp(),
            authored_at=to_char(clock_timestamp() AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'),phase=NULL,message=NULL,version=version+1,updated_at=now()
            WHERE id=$1 AND approved_at>clock_timestamp()-interval '15 minutes' RETURNING authored_at::timestamptz,EXISTS(SELECT FROM mira_improvements WHERE id=$1 AND owner=$3)")
            .bind(id).bind(token).bind(&self.owner).fetch_one(&mut *tx).await?;
        tx.commit().await?;
        Ok(Some((
            Attempt {
                id,
                token,
                version,
                draft,
                authored,
                hash,
            },
            proposal,
            plan,
        )))
    }
    pub(in crate::mira) async fn dispatch(
        &'static self,
        pool: &PgPool,
    ) -> Result<(), Error> {
        let Some((attempt, proposal, plan)) = self.claim(pool).await? else {
            return Ok(());
        };
        let reader = Reader {
            pool,
            provider: self,
            version: attempt.version,
            scope: Scope::Publication(&attempt),
        };
        let ok = tokio::time::timeout(
            Duration::from_secs(120),
            reader.publish(&attempt, proposal, plan),
        )
        .await
        .is_ok_and(|r| r.is_ok());
        attempt.finish(pool, self, ok).await
    }
}
