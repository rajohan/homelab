use super::{Connection, Runtime, Selections, same_path};
use crate::Error;
use crate::mira::{authority::RunPrincipal, executor::leases::Claim};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use std::path::Path;
use uuid::Uuid;

impl Runtime {
    /// Retired histories and deleted conversations survive executor restarts until Codex confirms deletion.
    pub(in crate::mira) async fn purge_threads(
        &self,
        pool: &PgPool,
    ) -> Result<(), Error> {
        let rows = sqlx::query(
            "SELECT c.id,c.owner,candidate.thread FROM mira_conversations c
             CROSS JOIN LATERAL (
               SELECT c.provider_thread AS thread WHERE c.deleted_at IS NOT NULL AND c.provider_thread IS NOT NULL
               UNION
               SELECT value FROM jsonb_array_elements_text(c.provider_retired_threads)
                 WHERE value IS DISTINCT FROM c.provider_thread
             ) candidate
             WHERE (c.provider_purge_retry_at IS NULL OR c.provider_purge_retry_at<=now())
               AND NOT EXISTS(SELECT 1 FROM mira_runs r WHERE r.conversation_id=c.id AND r.state IN ('queued','running'))
               AND NOT EXISTS(SELECT 1 FROM mira_conversations live WHERE live.provider_thread=candidate.thread AND live.deleted_at IS NULL)
             ORDER BY c.id,candidate.thread LIMIT 20"
        ).fetch_all(pool).await?;
        if rows.is_empty() {
            return Ok(());
        }
        let mut rpc = self.connect().await?;
        for row in rows {
            let chat: Uuid = row.get("id");
            let owner: String = row.get("owner");
            let thread: String = row.get("thread");
            let receipt = rpc
                .stored_thread("thread/delete", json!({"threadId":thread}))
                .await;
            if !matches!(receipt, Ok(None) | Ok(Some(serde_json::Value::Object(_)))) {
                sqlx::query("UPDATE mira_conversations SET provider_purge_retry_at=now()+interval '5 minutes' WHERE id=$1 AND owner=$2")
                    .bind(chat).bind(&owner).execute(pool).await?;
                // A timeout may leave an unread reply on this connection.
                rpc.close().await?;
                return Err(Error::precondition(
                    "Codex history deletion is awaiting a retry.",
                ));
            }
            let mut tx = pool.begin().await?;
            let cleared = sqlx::query("UPDATE mira_conversations SET
                provider_retired_threads=provider_retired_threads-$3::text,
                provider_thread=CASE WHEN provider_thread=$3 THEN NULL ELSE provider_thread END,
                provider_context_ready=CASE WHEN provider_thread=$3 THEN false ELSE provider_context_ready END,
                provider_policy_hash=CASE WHEN provider_thread=$3 THEN NULL ELSE provider_policy_hash END,
                provider_purge_retry_at=NULL
              WHERE id=$1 AND owner=$2 AND ((deleted_at IS NOT NULL AND provider_thread=$3)
                    OR (provider_thread IS DISTINCT FROM $3 AND provider_retired_threads ? $3))")
                .bind(chat).bind(&owner).bind(&thread).execute(&mut *tx).await?;
            if cleared.rows_affected() == 1 {
                crate::event_as(
                    &mut tx,
                    &owner,
                    "mira:cleanup",
                    "conversation.provider_deleted",
                    &chat.to_string(),
                )
                .await?;
            }
            tx.commit().await?;
        }
        rpc.close().await
    }
}

pub(super) const TOOL_NAMESPACE: &str = "homelab";
const POLICY: &str = include_str!("AGENTS.md");
fn invalid_thread() -> Error {
    Error::precondition("Codex returned an unexpected conversation.")
}

pub(super) fn validate(
    r: &Value,
    workspace: &Path,
    ephemeral: bool,
) -> Result<String, Error> {
    validate_bound(r, workspace, ephemeral, Binding::Local)
}

pub(super) fn remote_env(id: &str) -> Value {
    let root = super::worktree::ROOT;
    json!({"environmentId":id,"cwd":root,"runtimeWorkspaceRoots":[root]})
}
fn local_env(env: &Value, id: &str, workspace: &Path) -> bool {
    env["environmentId"] == id
        && same_path(&env["cwd"], workspace)
        && env["runtimeWorkspaceRoots"]
            .as_array()
            .is_some_and(|v| v.len() == 1 && same_path(&v[0], workspace))
}
pub(super) enum Binding<'a> {
    Local,
    Checkout(&'a str),
    ResumedCheckout(&'a str),
    CheckoutChild(&'a str),
}

pub(super) fn validate_bound(
    r: &Value,
    workspace: &Path,
    ephemeral: bool,
    binding: Binding<'_>,
) -> Result<String, Error> {
    let envs = r["thread"]["environments"]
        .as_array()
        .ok_or_else(invalid_thread)?;
    let scope = match (&binding, envs.as_slice()) {
        (Binding::Local, [env]) => local_env(env, "local", workspace),
        (
            Binding::Checkout(id)
            | Binding::ResumedCheckout(id)
            | Binding::CheckoutChild(id),
            [env],
        ) => {
            let root = super::worktree::ROOT;
            env["environmentId"] == *id
                && env["cwd"] == root
                && env["runtimeWorkspaceRoots"] == json!([root])
        }
        (Binding::ResumedCheckout(id), [_, _]) => {
            envs.iter().any(|e| local_env(e, "local", workspace))
                && envs.iter().any(|e| local_env(e, id, workspace))
        }
        _ => false,
    };
    let sandbox = if matches!(binding, Binding::CheckoutChild(_)) {
        r["approvalPolicy"] == "never"
            && r["sandbox"]["type"] == "externalSandbox"
            && r["sandbox"]["networkAccess"] == "restricted"
            && r["cwd"] == super::worktree::ROOT
    } else {
        r["approvalPolicy"] == "untrusted"
            && r["sandbox"]["type"] == "readOnly"
            && r["sandbox"].get("networkAccess").is_none_or(|v| v == false)
            && same_path(&r["cwd"], workspace)
    };
    if !scope
        || !sandbox
        || r["thread"]["ephemeral"] != ephemeral
        || r["modelProvider"] != "openai"
        || r["instructionSources"] != json!([])
    {
        return Err(invalid_thread());
    }
    let id = r["thread"]["id"].as_str().ok_or_else(invalid_thread)?;
    Uuid::parse_str(id).map_err(|_| invalid_thread())?;
    Ok(id.to_owned())
}

pub(super) struct Spec<'a> {
    workspace: &'a Path,
    params: Value,
    tools: Vec<Value>,
    pub(super) persistent: bool,
    pub(super) hash: String,
    /// The run works on a delegated assignment and starts no agents of its own, also
    /// once it edits in the workspace.
    solo: bool,
}

impl<'a> Spec<'a> {
    /// What the run's thread is started or resumed with. `compact_at` is the context, in
    /// tokens, at which Codex compacts the thread instead of at its own threshold.
    pub(super) fn new(
        runtime: &'a Runtime,
        claim: &Claim,
        principal: &RunPrincipal,
        task: &str,
        skills: &Selections,
        tools: Vec<Value>,
        compact_at: Option<u64>,
    ) -> Result<Self, Error> {
        let workspace = &runtime.config.workspace;
        // An agent working on a delegated assignment only reads; it starts no agents of
        // its own and makes no images.
        let children =
            principal.manual_activity() && claim.kind == "chat" && !claim.delegated;
        let mut params = json!({
            "model":claim.model, "cwd":workspace, "sandbox":"read-only", "approvalPolicy":"untrusted",
            "developerInstructions":format!("{}\n{}", POLICY.trim_end(),task),
            "config":{"web_search":if principal.web_search() {"live"} else {"disabled"},
                "features.image_generation":children && super::generated::configured(),
                "features.sleep_tool":children,
                "features.multi_agent":children,"features.multi_agent_v2":children,"features.multi_agent_v2_dynamic_tools":children}
        });
        let tools = if tools.is_empty() {
            vec![]
        } else {
            vec![json!({"type":"namespace","name":TOOL_NAMESPACE,
                "description":"Homelab dashboard and Mira tools.","tools":tools})]
        };
        let fingerprint = serde_json::to_vec(&(
            "homelab-chat-thread-v1",
            &claim.owner,
            claim.chat,
            &params,
            &tools,
            skills,
            crate::mira::skills::catalog_hash()?,
            &runtime.manifest.version,
        ))?;
        // Set after the fingerprint: a stored thread stays valid when the limit changes,
        // and is resumed with the new one.
        if let Some(tokens) = compact_at {
            params["config"]["model_auto_compact_token_limit"] = json!(tokens);
        }
        Ok(Self {
            workspace,
            params,
            tools,
            persistent: principal.manual_activity() && claim.files.is_empty(),
            hash: crate::ops::sha256(&fingerprint),
            solo: claim.delegated,
        })
    }

    pub(super) async fn activate(
        &self,
        rpc: &mut Connection,
        thread: &str,
        id: &str,
        ephemeral: bool,
    ) -> Result<String, Error> {
        let mut params = self.params.clone();
        for key in ["features.shell_tool", "features.unified_exec"] {
            params["config"][key] = json!(true);
        }
        for key in [
            "features.multi_agent",
            "features.multi_agent_v2",
            "features.multi_agent_v2_dynamic_tools",
        ] {
            params["config"][key] = json!(!self.solo);
        }
        // Ephemeral threads have no rollout to resume. Keep image-bearing continuations ephemeral.
        if ephemeral {
            params["environments"] = json!([remote_env(id)]);
            params["dynamicTools"] = json!(self.tools);
            params["ephemeral"] = json!(true);
            params["allowProviderModelFallback"] = json!(false);
            let result = rpc.request("thread/start", params).await?;
            return validate_bound(&result, self.workspace, true, Binding::Checkout(id));
        }
        if rpc
            .request("thread/unsubscribe", json!({"threadId":thread}))
            .await?["status"]
            != "unsubscribed"
        {
            return Err(invalid_thread());
        }
        params["threadId"] = json!(thread);
        params["excludeTurns"] = json!(true);
        let result = rpc.request("thread/resume", params).await?;
        let restored =
            validate_bound(&result, self.workspace, false, Binding::ResumedCheckout(id))?;
        if restored != thread {
            return Err(invalid_thread());
        }
        Ok(restored)
    }

    pub(super) async fn start(
        &self,
        rpc: &mut Connection,
        ephemeral: bool,
    ) -> Result<String, Error> {
        let mut params = self.params.clone();
        params["dynamicTools"] = json!(self.tools);
        params["allowProviderModelFallback"] = json!(false);
        params["ephemeral"] = json!(ephemeral);
        let response = rpc.request("thread/start", params).await?;
        validate(&response, self.workspace, ephemeral)
    }
}

pub(super) struct Session {
    thread: Option<String>,
    policy: Option<String>,
    ready: bool,
}

impl Session {
    // Invalidate the checkpoint before contacting Codex. A crash cannot make an
    // interrupted provider turn authoritative for the next operator message.
    pub(super) async fn take(pool: &PgPool, claim: &Claim) -> Result<Self, Error> {
        let row = sqlx::query("WITH prior AS MATERIALIZED (
            SELECT c.id,c.provider_thread,c.provider_policy_hash,c.provider_context_ready
              FROM mira_conversations c JOIN mira_runs r ON r.conversation_id=c.id AND r.owner=c.owner
             WHERE c.id=$1 AND c.owner=$2 AND c.deleted_at IS NULL AND c.archived_at IS NULL
               AND r.id=$3 AND r.lease_token=$4 AND r.state='running' AND NOT r.cancel_requested
               AND r.lease_expires_at>clock_timestamp() FOR UPDATE OF c)
            UPDATE mira_conversations c SET provider_context_ready=false FROM prior p WHERE c.id=p.id
            RETURNING p.provider_thread,p.provider_policy_hash,p.provider_context_ready")
            .bind(claim.chat).bind(&claim.owner).bind(claim.id).bind(claim.token)
            .fetch_optional(pool).await?.ok_or_else(||Error::conflict("The run lease changed."))?;
        Ok(Self {
            thread: row.get("provider_thread"),
            policy: row.get("provider_policy_hash"),
            ready: row.get("provider_context_ready"),
        })
    }

    pub(super) async fn resume(
        &self,
        rpc: &mut Connection,
        spec: &Spec<'_>,
    ) -> Result<Option<String>, Error> {
        let Some(id) = self.thread.as_deref() else {
            return Ok(None);
        };
        if !spec.persistent || !self.ready || self.policy.as_ref() != Some(&spec.hash) {
            return Ok(None);
        }
        let mut params = spec.params.clone();
        params["threadId"] = json!(id);
        params["excludeTurns"] = json!(true);
        let Some(r) = rpc.stored_thread("thread/resume", params).await? else {
            return Ok(None);
        };
        let actual = validate(&r, spec.workspace, false)?;
        if actual != id {
            return Err(invalid_thread());
        }
        Ok(Some(actual))
    }

    pub(super) async fn replace(
        &self,
        pool: &PgPool,
        claim: &Claim,
        new: Option<&str>,
        hash: &str,
    ) -> Result<(), Error> {
        let changed=sqlx::query("UPDATE mira_conversations c SET
            provider_retired_threads=CASE WHEN provider_thread IS NOT NULL AND NOT provider_retired_threads ? provider_thread
                THEN provider_retired_threads || to_jsonb(provider_thread) ELSE provider_retired_threads END,
            provider_thread=$1,provider_policy_hash=$2,provider_purge_retry_at=NULL
            WHERE id=$3 AND owner=$4 AND provider_thread IS NOT DISTINCT FROM $5
              AND archived_at IS NULL AND deleted_at IS NULL
              AND EXISTS(SELECT 1 FROM mira_runs r WHERE r.id=$6 AND r.lease_token=$7 AND r.conversation_id=c.id
                  AND r.owner=c.owner AND r.state='running' AND NOT r.cancel_requested AND r.lease_expires_at>clock_timestamp())")
            .bind(new).bind(new.map(|_|hash)).bind(claim.chat).bind(&claim.owner).bind(&self.thread)
            .bind(claim.id).bind(claim.token).execute(pool).await?;
        if changed.rows_affected() != 1 {
            return Err(Error::conflict(
                "The conversation changed before the run started.",
            ));
        }
        Ok(())
    }
}
