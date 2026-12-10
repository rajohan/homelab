//! Tool calls a model makes during a run. Authority, receipts and dispatch are the same
//! for every provider; a runtime only translates the call and its result.
use crate::{
    Error,
    mira::{authority::RunPrincipal, executor::leases::Claim},
};
use rmcp::model::Tool;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashSet;
use uuid::Uuid;

/// The most tool calls one run may make, its subagents' included.
const CALLS: usize = 16_384;

/// One piece of a tool result, in no provider's wire format.
pub(in crate::mira) enum Content {
    Text(String),
    /// Standard base64 image bytes.
    Image {
        media_type: String,
        data: String,
    },
}

/// The tools a run may be offered: those its principal allows, without the screen tools
/// when the selected model cannot read images.
pub(in crate::mira) fn offered<'a>(
    claim: &'a Claim,
    principal: &'a RunPrincipal,
) -> impl Iterator<Item = &'static Tool> + 'a {
    crate::mcp::catalog()
        .iter()
        .filter(move |(op, _)| {
            principal.allows(op)
                && (claim.images || !crate::companion::model::handles(op))
        })
        .map(|(_, tool)| tool)
}

/// The calls a run has taken, by identifier: a provider that repeats a call, or a run
/// that has made `CALLS` calls, is refused before anything is dispatched.
#[derive(Default)]
pub(in crate::mira) struct Ledger(HashSet<String>);
impl Ledger {
    pub(in crate::mira) fn admit(&mut self, id: &str) -> Result<(), Error> {
        if self.0.len() >= CALLS || !self.0.insert(id.to_owned()) {
            return Err(Error::conflict(
                "This tool call was already received or the call limit was reached.",
            ));
        }
        Ok(())
    }
}

/// The order a run's tool calls run in when the provider sends several at once: calls
/// that only read overlap, and any other call has the run to itself, so a change never
/// races another call of the same run.
#[derive(Default)]
pub(in crate::mira) struct Order(tokio::sync::RwLock<()>);
impl Order {
    /// Run `work`, the call of `tool`, in its turn.
    pub(in crate::mira) async fn run<T>(
        &self,
        tool: &str,
        work: impl Future<Output = T>,
    ) -> T {
        if concurrent(tool) {
            let _shared = self.0.read().await;
            work.await
        } else {
            let _alone = self.0.write().await;
            work.await
        }
    }
}

/// Whether a call of `tool` only reads, whatever its arguments, so it may run alongside
/// other such calls. A provider is told so, and may then send several at once. Only the
/// dashboard's report-only readers do: the browser and the screen take one command at a
/// time, and Mira's own tools keep the order the model called them in.
pub(in crate::mira) fn concurrent(tool: &str) -> bool {
    crate::mcp::operation(tool).is_some_and(|operation| {
        crate::ops::grant(operation).is_some() && crate::ops::read_only(operation)
    })
}

/// Whether calling `operation` with `input` changes nothing, so its receipt is read-only.
fn read_only(operation: &str, input: &Value) -> bool {
    let browser_mutation = crate::browser::model::handles(operation)
        && !(matches!(operation, "mira_browser_observe" | "mira_browser_wait")
            || operation == "mira_browser_tabs" && input["action"] == "list");
    let dashboard_write =
        crate::ops::grant(operation).is_some() && !crate::ops::read_only(operation);
    operation == "mira_computer_observe"
        || !dashboard_write
            && !matches!(
                operation,
                crate::mira::operations::PUBLISH | crate::mira::operations::RESUME
            )
            && !browser_mutation
            && operation != "mira_computer_input"
            && !(operation == "mira_computer_wait" && input.get("requestMode").is_some())
            && !transactional(operation)
            && !matches!(
                operation,
                "browser_request"
                    | "browser_stop"
                    | "mira_code_workspace_open"
                    | "mira_agents_pass"
            )
}

/// Whether `operation` settles its own receipt, because its effect is decided later or
/// elsewhere.
fn transactional(operation: &str) -> bool {
    matches!(
        operation,
        "mira_computer_observe"
            | "mira_computer_input"
            | "mira_request_user_input"
            | crate::mira::operations::PROPOSE
    ) || crate::mira::product::change(operation)
}

/// One tool call a model made during a run.
pub(in crate::mira) struct Invocation<'a> {
    /// Unique within the run. A repeated identifier is refused.
    pub id: &'a str,
    pub tool: &'a str,
    pub arguments: &'a Value,
    /// The subagent thread that made the call, when it was not the run itself.
    pub child: Option<Uuid>,
}

/// Run one tool call for a claimed run: check the run may use the tool, record a receipt,
/// dispatch it, and settle the receipt with the outcome. `turn` is the provider turn the run
/// has recorded; the receipt is only settled while the run still owns that turn.
pub(in crate::mira) async fn call(
    pool: &PgPool,
    claim: &Claim,
    principal: &RunPrincipal,
    turn: &str,
    invocation: Invocation<'_>,
) -> Result<Vec<Content>, Error> {
    let Invocation {
        id: call,
        tool,
        arguments: input,
        child,
    } = invocation;
    let operation = crate::mcp::operation(tool)
        .filter(|op| principal.allows(op))
        .ok_or_else(|| Error::forbidden("Tool unavailable for this run."))?;
    if !claim.images && crate::companion::model::handles(operation) {
        return Err(Error::forbidden(
            "The selected model cannot observe a computer screen.",
        ));
    }
    if child.is_some() && !crate::mira::authority::delegated_read(operation) {
        return Err(Error::forbidden(
            "This tool cannot be delegated to a subagent.",
        ));
    }
    if !input.is_object() {
        return Err(Error::bad("Tool arguments must be an object."));
    }
    let rid = Uuid::now_v7();
    let native_command =
        matches!(operation, "mira_computer_observe" | "mira_computer_input");
    let transactional = transactional(operation);
    let dashboard_write =
        crate::ops::grant(operation).is_some() && !crate::ops::read_only(operation);
    let read_only = read_only(operation, input);
    let saved=sqlx::query("INSERT INTO mira_tool_receipts(id,run_id,call_id,tool,input_hash,state,read_only,agent_thread_id) SELECT $1,id,$4,$5,encode(sha256(convert_to($6,'UTF8')),'hex'),'running',$8,$9 FROM mira_runs WHERE id=$2 AND lease_token=$3 AND state='running' AND NOT cancel_requested AND lease_expires_at>clock_timestamp() AND provider_turn=$7 AND ($9::uuid IS NULL OR EXISTS(SELECT 1 FROM mira_subagents a WHERE a.run_id=mira_runs.id AND a.thread_id=$9 AND a.state='running')) ON CONFLICT(run_id,call_id) DO NOTHING")
      .bind(rid).bind(claim.id).bind(claim.token).bind(call).bind(tool).bind(serde_json::to_string(input)?).bind(turn).bind(read_only).bind(child).execute(pool).await?;
    if saved.rows_affected() != 1 {
        return Err(Error::conflict(
            "This receipt is already recorded or the run is no longer active.",
        ));
    }
    // A lost reply can leave one effect uncertain. Fence that particular call,
    // while allowing the continuation to inspect its destination and do other work.
    // The continuation's request names the run it resumes, which need not be the latest.
    let replay = !read_only && sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT FROM mira_audit a JOIN mira_runs resumed ON resumed.id=a.id AND resumed.owner=a.owner
             JOIN mira_runs previous ON previous.owner=resumed.owner
                 AND previous.conversation_id=resumed.conversation_id AND previous.id<resumed.id
                 AND resumed.request_key=resumed.owner||':'||previous.assistant_message_id::text
             JOIN mira_tool_receipts old ON old.run_id=previous.id
             JOIN mira_tool_receipts new ON new.id=$2 AND new.run_id=resumed.id AND new.tool=old.tool AND new.input_hash=old.input_hash
             WHERE a.id=$1 AND a.actor='mira:scheduler' AND a.action='run.recovery_queued'
                 AND NOT old.read_only AND old.state IN ('unknown','running','awaiting_approval'))"
    ).bind(claim.id).bind(rid).fetch_one(pool).await?;
    let result = if replay {
        Err(Error::conflict(
            "This action was already requested and its outcome is unresolved. Inspect the existing action or destination before continuing.",
        ))
    } else {
        crate::mira::RECEIPT
            .scope(
                rid,
                crate::dispatch_run(pool, principal, tool, input.clone()),
            )
            .await
    };
    if !transactional || result.is_err() {
        let current = principal.refresh_for(pool, operation).await?;
        let allowed = current.allows(operation);
        let (state, message) = match &result {
            Ok(_) => ("succeeded", None),
            Err(e) => ("failed", Some(e.1.as_str())),
        };
        let detail = (allowed && current.manual_activity()).then(|| {
            let failed = json!({"state":state});
            crate::mira::activity::evidence::summarize(
                tool,
                input,
                result.as_ref().unwrap_or(&failed),
            )
        });
        let saved=sqlx::query("UPDATE mira_tool_receipts t SET state=$2,message=$3,command_record=COALESCE(command_record,$5),finished_at=clock_timestamp()
            FROM mira_runs r WHERE t.id=$1 AND t.run_id=r.id AND t.state='running' AND r.state='running'
               AND NOT r.cancel_requested AND r.lease_token=$4 AND r.lease_expires_at>clock_timestamp() AND r.provider_turn=$6")
            .bind(rid).bind(state).bind(message).bind(claim.token).bind(detail).bind(turn).execute(pool).await?;
        if saved.rows_affected() != 1 {
            if (native_command
                || dashboard_write
                || matches!(
                    operation,
                    crate::mira::operations::PUBLISH | crate::mira::operations::RESUME
                ))
                && let Err(err) = result
            {
                return Err(err);
            }
            return Err(Error::conflict("The run no longer owns this receipt."));
        }
        if !allowed {
            return Err(Error::forbidden("Access to this result was withdrawn."));
        }
    }
    let result = result?;
    if super::visual::observation(operation) {
        return super::visual::content(result, operation);
    }
    let result = if crate::ops::read_only(operation) {
        crate::ops::projection::for_model(result)?
    } else {
        result
    };
    let text = serde_json::to_string(&result)?;
    if text.len() > 256_000 {
        return Err(Error::bad(
            "This result exceeds the tool response size. Narrow the query.",
        ));
    }
    if operation == "mira_code_workspace_open" {
        crate::mira::codex::worktree::Worktree::confirm_open(claim.id);
    }
    Ok(vec![Content::Text(text)])
}

/// A tool call the provider ran itself, such as its own web search.
pub(in crate::mira) struct Native<'a> {
    /// Identifies the call within the run.
    pub hash: &'a str,
    pub tool: &'a str,
    /// `succeeded`, `failed` or `rejected`.
    pub state: &'a str,
    /// What the run's activity shows of it.
    pub record: Value,
    /// The subagent thread that made the call, when it was not the run itself.
    pub child: Option<Uuid>,
}

/// Save a call the provider ran itself among the run's receipts, once. Only an operator's
/// own run that still works on `turn` keeps one.
pub(in crate::mira) async fn receipt(
    pool: &PgPool,
    claim: &Claim,
    turn: &str,
    call: Native<'_>,
) -> Result<(), Error> {
    sqlx::query("INSERT INTO mira_tool_receipts(id,run_id,call_id,tool,read_only,input_hash,state,command_record,finished_at,agent_thread_id)
        SELECT $1,r.id,'provider:'||$2,$8,$8='web_search',$2,$9,$3,clock_timestamp(),$10
        FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
        WHERE r.id=$4 AND r.owner=$5 AND r.manual AND r.automation_id IS NULL AND r.state='running'
            AND NOT r.cancel_requested AND r.provider_turn=$6 AND r.lease_token=$7 AND r.lease_expires_at>clock_timestamp()
            AND ($10::uuid IS NULL OR EXISTS(SELECT 1 FROM mira_subagents a WHERE a.run_id=r.id AND a.thread_id=$10))
            AND c.deleted_at IS NULL AND c.archived_at IS NULL FOR SHARE OF c,r
        ON CONFLICT(run_id,call_id) DO NOTHING")
        .bind(Uuid::now_v7()).bind(call.hash).bind(call.record).bind(claim.id).bind(&claim.owner).bind(turn)
        .bind(claim.token).bind(call.tool).bind(call.state).bind(call.child).execute(pool).await?;
    Ok(())
}
