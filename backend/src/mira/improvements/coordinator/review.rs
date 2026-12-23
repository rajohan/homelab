//! A proposal review precedes the lead's submission. Only the check runner
//! produces the normalized patch. Bind a second, tool-free pass to that artifact.
use super::*;
use crate::{
    mira::flows::{
        Flow, Kind,
        review::{self, Evidence, ResultKind},
    },
    ops::sha256,
};
use homelab_workspace::check::{ARTIFACT_BYTES, REPOSITORY};
use sqlx::types::Json;
use std::time::Duration;

pub(super) struct Approval {
    flow_run: Uuid,
    digest: String,
}

impl Approval {
    /// Save the reviewed digest under the same lock as the publication. The
    /// ordinary publication guard also matches this digest against the input.
    pub(super) async fn record(self, tx: &mut Tx<'_>, a: &Attempt) -> Result<(), Error> {
        let updated = sqlx::query("UPDATE mira_flow_runs f SET requires_review=true,edits_sha256=$4,updated_at=clock_timestamp()
            WHERE f.id=$1 AND f.owner=$2 AND f.parent_run_id=$3 AND f.direct AND f.state='completed'
            AND EXISTS(SELECT FROM mira_improvements i JOIN mira_code_jobs j ON j.id=i.id AND j.owner=i.owner
              WHERE i.id=$5 AND i.owner=f.owner AND i.run_id=f.parent_run_id AND i.content_hash=$6
                AND i.check_hash=j.content_hash AND j.content#>>'{inputs,0,sha256}'=$4)")
            .bind(self.flow_run).bind(&a.owner).bind(a.run).bind(&self.digest).bind(a.id).bind(&a.hash)
            .execute(&mut **tx).await?;
        require_changed(updated.rows_affected())?;
        crate::event_as(
            tx,
            &a.owner,
            &a.actor(),
            "improvement.edits_reviewed",
            &a.id.to_string(),
        )
        .await?;
        Ok(())
    }
}

fn incomplete() -> Error {
    Error::precondition(
        "The complete checked change is unavailable for specialist review.",
    )
}

fn verify(
    commit: &str,
    edits: &[u8],
    patch: &str,
    result: &[u8],
) -> Result<Value, Error> {
    let report: Value = serde_json::from_slice(result).map_err(|_| incomplete())?;
    if report["ok"] != true
        || report["repository"] != REPOSITORY
        || report["commit"] != commit
        || report["inputEditsSha256"] != sha256(edits)
        || report["normalizedPatchSha256"] != sha256(patch.as_bytes())
        || !patch.starts_with("diff --git ")
        || patch
            .lines()
            .any(|line| line == "GIT binary patch" || line.starts_with("Binary files "))
        || report["steps"].as_array().is_none_or(Vec::is_empty)
    {
        return Err(incomplete());
    }
    Ok(report)
}

impl Attempt {
    async fn artifact(&self, pool: &PgPool, name: &str) -> Result<Vec<u8>, Error> {
        let files=sqlx::query_as::<_,(Uuid,i32,String)>("SELECT a.id,a.bytes,a.sha256
            FROM mira_code_jobs j CROSS JOIN LATERAL jsonb_array_elements(j.files) f
            JOIN mira_attachments a ON a.id::text=f->>'id' AND a.name=f->>'name'
            WHERE j.owner=$1 AND j.id=$2 AND a.work_job_id=j.id AND a.owner=j.owner AND a.name=$3
            AND a.deleted_at IS NULL AND a.ready_at IS NOT NULL AND a.bytes BETWEEN 1 AND $4 LIMIT 2")
            .bind(&self.owner).bind(self.id).bind(name).bind(ARTIFACT_BYTES as i32).fetch_all(pool).await?;
        let [(id, bytes, digest)] = files.as_slice() else {
            return Err(incomplete());
        };
        crate::attachments::verified_bytes(*id, *bytes, digest)
            .await
            .map_err(|_| incomplete())
    }

    async fn renew_review(&self, pool: &PgPool) -> Result<(), Error> {
        let mut tx = self.guarded(pool).await?;
        sqlx::query("UPDATE mira_improvements SET lease_expires_at=clock_timestamp()+interval '3 minutes'
            WHERE id=$1 AND lease_token=$2").bind(self.id).bind(self.token).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    pub(super) async fn review_checked(
        &self,
        pool: &PgPool,
        runtime: &impl Runtime,
        proposal: &Submission,
        bytes: &[u8],
    ) -> Result<Option<Approval>, Error> {
        let row=sqlx::query("SELECT a.flow,f.id,f.details->'recipe' AS recipe,m.content,
            r.effective_settings->>'provider' AS provider,r.settings->>'agent' AS lead
            FROM mira_runs r JOIN mira_automations a ON a.id=r.automation_id AND a.owner=r.owner
            JOIN mira_messages m ON m.id=r.user_message_id AND m.conversation_id=r.conversation_id
            LEFT JOIN mira_flow_runs f ON f.parent_run_id=r.id AND f.owner=r.owner AND f.direct AND f.state='completed'
            WHERE r.id=$1 AND r.owner=$2 AND a.id=$3 AND a.flow IS NOT DISTINCT FROM m.work_context->'investigation'")
            .bind(self.run).bind(&self.owner).bind(self.automation).fetch_optional(pool).await?.ok_or_else(incomplete)?;
        let Some(Json(pin)) = row.try_get::<Option<Json<Versioned>>, _>("flow")? else {
            return Ok(None);
        };
        let Some(Json(flow)) = row.try_get::<Option<Json<Flow>>, _>("recipe")? else {
            return Err(incomplete());
        };
        if (flow.id, flow.version) != (pin.id, pin.version) {
            return Err(incomplete());
        }
        let mut reviews = flow
            .steps
            .iter()
            .filter(|s| s.kind == Kind::Review)
            .peekable();
        if reviews.peek().is_none() {
            return Ok(None);
        }
        let provider = row
            .get::<Option<String>, _>("provider")
            .ok_or_else(incomplete)?;
        flow.check_submitter(row.get("lead"))?;
        let patch = String::from_utf8(self.artifact(pool, "changes.txt").await?)
            .map_err(|_| incomplete())?;
        let result = self.artifact(pool, "check-result.json").await?;
        let report = verify(&proposal.commit, bytes, &patch, &result)?;
        let answer = format!("{}\n\n{}", proposal.title, proposal.body);
        for step in reviews {
            let evidence = Evidence::new(
                row.get("content"),
                &answer,
                &report,
                Some((bytes, &patch)),
                &[],
                &step.brief,
            )?;
            let candidates =
                review::reviewers(pool, &self.owner, step, &provider).await?;
            let verdict = review::ask(runtime, candidates, &evidence, async |_| {
                self.renew_review(pool).await
            });
            tokio::pin!(verdict);
            let decision = loop {
                tokio::select! {
                    outcome=&mut verdict=>break outcome?,
                    _=tokio::time::sleep(Duration::from_secs(15))=>self.renew_review(pool).await?,
                }
            };
            if !matches!(decision.verdict, ResultKind::Approved) {
                let reason = decision.findings();
                let summary = reason.first().unwrap_or(&decision.note).replace('`', "'");
                return Err(Error::precondition(&format!(
                    "Specialist review stopped publication of the checked change.\n\n```text\n{summary}\n```"
                )));
            }
        }
        Ok(Some(Approval {
            flow_run: row.get("id"),
            digest: sha256(bytes),
        }))
    }
}
