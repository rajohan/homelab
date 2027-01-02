//! Tool calls a model makes during a run. Authority, receipts and dispatch are the same
//! for every provider; a runtime only translates the call and its result.
use crate::{
    Error,
    mira::{authority::RunPrincipal, executor::leases::Claim, operations},
};
use rmcp::model::Tool;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    cell::Cell,
    collections::HashSet,
    sync::{Arc, Mutex, PoisonError},
};
use tokio::sync::{OwnedRwLockWriteGuard, RwLock};
use uuid::Uuid;

/// The most tool calls one run may make.
const CALLS: usize = 16_384;

tokio::task_local! {
    /// What the activity row says if the tool call in this scope fails, when the
    /// operator may read more than the model.
    static OPERATOR_NOTE: Arc<Mutex<Option<String>>>;
}

/// Show `text` on the activity row in place of the error the model reads, should the
/// current tool call fail.
#[cfg(unix)]
pub(in crate::mira) fn note_for_operator(text: String) {
    let _ = OPERATOR_NOTE.try_with(|note| {
        *note.lock().unwrap_or_else(PoisonError::into_inner) = Some(text);
    });
}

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

tokio::task_local! {
    // Scoped to the one exclusive invocation, including when a provider polls
    // several invocations on one task. Cancellation drops any held guard.
    static REPORT_BARRIER: Cell<Option<OwnedRwLockWriteGuard<()>>>;
}

/// Mutations stay serialized even while one waits for a decision. Only
/// independent dashboard reports can run during that wait.
#[derive(Default)]
pub(in crate::mira) struct Order {
    exclusive: tokio::sync::Mutex<()>,
    reports: Arc<RwLock<()>>,
}
impl Order {
    /// Run `work`, the call of `tool`, in its turn.
    pub(in crate::mira) async fn run<T>(
        &self,
        tool: &str,
        work: impl Future<Output = T>,
    ) -> T {
        if concurrent(tool) {
            let _shared = self.reports.read().await;
            work.await
        } else {
            let _alone = self.exclusive.lock().await;
            let guard = self.reports.clone().write_owned().await;
            REPORT_BARRIER.scope(Cell::new(Some(guard)), work).await
        }
    }

    /// Yield to reports only between approval polls. Always resume exclusively
    /// before checking the lease, expiry and exact proposal again.
    pub(in crate::mira) async fn wait_for_operator(delay: std::time::Duration) {
        let reports = REPORT_BARRIER
            .try_with(|slot| {
                slot.take()
                    .map(|guard| OwnedRwLockWriteGuard::rwlock(&guard).clone())
            })
            .ok()
            .flatten();
        tokio::time::sleep(delay).await;
        if let Some(reports) = reports {
            let guard = reports.write_owned().await;
            REPORT_BARRIER.with(|slot| slot.set(Some(guard)));
        }
    }
}

/// How a run records a permitted invocation. The principal still decides access,
/// and each destination rechecks authority. Unknown calls never qualify as reads.
#[derive(Clone, Copy, PartialEq)]
enum Policy {
    /// Report-only dashboard readers may overlap and support result projection.
    Report,
    Read,
    Change,
    /// The destination can record an uncertain outcome before returning an error.
    Remote,
    /// Settled by the destination, sometimes only after approval.
    Transaction,
    ScreenObservation,
    ScreenInput,
    Tabs,
}

fn policy(op: &str) -> Policy {
    use crate::mira::{authority, dashboard, operations, product};
    if dashboard::operation(op) {
        return if dashboard::report(op) {
            Policy::Report
        } else if dashboard::read(op) {
            Policy::Read
        } else {
            Policy::Remote
        };
    }
    match op {
        _ if crate::mira::operator::read_grant(op).is_some() => Policy::Read,
        crate::mira::operator::ACTIONS => Policy::Read,
        crate::mira::operator::REQUEST => Policy::Transaction,
        "mira_computer_observe" => Policy::ScreenObservation,
        "mira_computer_input" => Policy::ScreenInput,
        "mira_computer_wait" => Policy::Read,
        "mira_browser_tabs" => Policy::Tabs,
        operations::PUBLISH
        | operations::SSH
        | operations::GH
        | operations::TERMINAL
        | super::workspace::NETWORK => Policy::Remote,
        "mira_request_user_input"
        | operations::PROPOSE
        | operations::backup::BACKUP
        | crate::mira::integration_records::mail::inbox::organize::PROPOSE => {
            Policy::Transaction
        }
        _ if product::change(op) => Policy::Transaction,
        // A wait that consumes answers promotes its receipt in the same transaction.
        "mira_flows_available"
        | "mira_wait"
        | "mira_collaborate"
        | "mira_browser_observe"
        | "mira_checkout_read"
        | "mira_checkout_search"
        | "mira_improvement_status"
        | "mira_dependency_package"
        | "mira_conversation_history"
        | "mira_work_results"
        | "mira_history_read"
        | "mira_history_titles"
        | "mira_history_search"
        | "mira_homelab_targets"
        | "mira_homelab_inspect"
        | operations::DIAGNOSE => Policy::Read,
        _ if authority::delegated_read(op) => Policy::Read,
        _ => Policy::Change,
    }
}

impl Policy {
    fn read_only(self, input: &Value) -> bool {
        match self {
            Self::Read | Self::Report | Self::ScreenObservation => true,
            Self::Tabs => input["action"] == "list",
            _ => false,
        }
    }

    fn transactional(self) -> bool {
        matches!(
            self,
            Self::Transaction | Self::ScreenObservation | Self::ScreenInput
        )
    }

    fn may_settle_error(self) -> bool {
        matches!(
            self,
            Self::Remote | Self::ScreenObservation | Self::ScreenInput
        )
    }
}

/// Use the same concurrency rule for provider hints and the run's lock.
pub(in crate::mira) fn concurrent(tool: &str) -> bool {
    crate::mcp::operation(tool).is_some_and(|op| policy(op) == Policy::Report)
}

/// One tool call a model made during a run.
pub(in crate::mira) struct Invocation<'a> {
    /// Unique within this model session. A repeated identifier is refused.
    pub id: &'a str,
    pub tool: &'a str,
    pub arguments: &'a Value,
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
    } = invocation;
    let operation = crate::mcp::operation(tool)
        .filter(|op| principal.allows(op))
        .ok_or_else(|| Error::forbidden("Tool unavailable for this run."))?;
    if !claim.images && crate::companion::model::handles(operation) {
        return Err(Error::forbidden(
            "The selected model cannot observe a computer screen.",
        ));
    }
    if !input.is_object() {
        return Err(Error::bad("Tool arguments must be an object."));
    }
    if let Some(refused) = super::continuation::refused(operation) {
        return Err(refused);
    }
    let normalized = if operation == operations::SSH {
        operations::normalize_ssh(input)
    } else {
        None
    };
    let input = normalized.as_ref().unwrap_or(input);
    // A replacement lead can continue from confirmed task progress even when
    // the board column (and thus work.version) stayed unchanged.
    if claim.handoff.is_some()
        && matches!(operation, "tasks.addProgress" | "tasks.changeProgress")
        && sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT FROM mira_tool_receipts WHERE run_id=$1 AND tool=$2
                AND input_hash=encode(sha256(convert_to($3,'UTF8')),'hex') AND state='succeeded')",
        )
        .bind(claim.id)
        .bind(tool)
        .bind(serde_json::to_string(input)?)
        .fetch_one(pool)
        .await?
    {
        return Err(Error::conflict(
            "This progress was already saved. Read the current task and progress before continuing.",
        ));
    }
    let rid = Uuid::now_v7();
    // The daily sessions share a run ID. Namespace even provider-supplied
    // IDs so that a personal read cannot count as shared review evidence.
    let scoped;
    if principal.partner().map(|p| p.id) != claim.peer.as_ref().map(|p| p.id) {
        return Err(Error::forbidden("The collaboration scope changed."));
    }
    let turn = if let Some(peer) = principal.partner() {
        peer.validate(operation, input)?;
        peer.turn.as_str()
    } else {
        turn
    };
    let call = if let Some(peer) = &claim.peer {
        scoped = format!("partner:{}:{call}", peer.id);
        scoped.as_str()
    } else if claim.kind == "memory" {
        let scope = if principal.reviewing_knowledge() {
            "knowledge"
        } else {
            "memory"
        };
        scoped = format!("{scope}:{call}");
        scoped.as_str()
    } else {
        call
    };
    let policy = policy(operation);
    let read_only = policy.read_only(input);
    let reading = if read_only && principal.manual_activity() {
        crate::mira::activity::evidence::reading(tool, input)
    } else {
        None
    };
    let saved=sqlx::query("INSERT INTO mira_tool_receipts(id,run_id,call_id,tool,input_hash,state,read_only,message) SELECT $1,id,$4,$5,encode(sha256(convert_to($6,'UTF8')),'hex'),'running',$8,$9 FROM mira_runs WHERE id=$2 AND lease_token=$3 AND state='running' AND NOT cancel_requested AND lease_expires_at>clock_timestamp() AND provider_turn=$7 ON CONFLICT(run_id,call_id) DO NOTHING")
      .bind(rid).bind(claim.id).bind(claim.token).bind(call).bind(tool).bind(serde_json::to_string(input)?).bind(turn).bind(read_only).bind(reading).execute(pool).await?;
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
    let note = Arc::new(Mutex::new(None));
    let result = if replay {
        Err(Error::conflict(
            "This action was already requested and its outcome is unresolved. Inspect the existing action or destination before continuing.",
        ))
    } else {
        OPERATOR_NOTE
            .scope(
                note.clone(),
                crate::mira::RECEIPT.scope(
                    rid,
                    crate::dispatch_run(pool, principal, tool, input.clone()),
                ),
            )
            .await
    };
    let note = note.lock().unwrap_or_else(PoisonError::into_inner).take();
    let mut visible = false;
    if !policy.transactional() || result.is_err() {
        let current = principal.refresh_for(pool, operation).await?;
        let allowed = current.allows(operation);
        let (state, message) = match &result {
            Ok(_) => ("succeeded", None),
            Err(e) => ("failed", Some(note.as_deref().unwrap_or(e.1.as_str()))),
        };
        let detail = (allowed && current.manual_activity()).then(|| {
            let failed = json!({"state":state});
            crate::mira::activity::evidence::summarize(
                tool,
                input,
                result.as_ref().unwrap_or(&failed),
            )
        });
        let follow =
            result.as_ref().ok().filter(|_| allowed).and_then(|value| {
                crate::mira::follow::submitted(&current, operation, value)
            });
        let message = if follow.is_some() {
            Some("Job queued. Waiting for the outcome.")
        } else {
            message
        };
        let change = result
            .as_ref()
            .ok()
            .filter(|_| {
                allowed
                    && matches!(operation, "mira_checkout_write" | "mira_checkout_edit")
            })
            .and_then(|v| v["path"].as_str())
            .map(|path| json!({"path":path}));
        let saved=sqlx::query_scalar::<_,bool>("UPDATE mira_tool_receipts t SET state=$2,message=$3,file_change=$8,command_record=COALESCE(command_record,$5),proposal=COALESCE($7,proposal),finished_at=clock_timestamp()
            FROM mira_runs r WHERE t.id=$1 AND t.run_id=r.id AND t.state='running' AND r.state='running'
               AND NOT r.cancel_requested AND r.lease_token=$4 AND r.lease_expires_at>clock_timestamp() AND r.provider_turn=$6
            RETURNING (t.command_record->'withheld' = 'false'::jsonb) IS TRUE")
            .bind(rid).bind(state).bind(message).bind(claim.token).bind(detail).bind(turn).bind(follow).bind(change).fetch_optional(pool).await?;
        let Some(recorded) = saved else {
            // The dashboard owner settles a control before the executor sees
            // the outcome. Preserve its refusal or uncertain result.
            if (policy.may_settle_error() || operation == crate::mira::operator::REQUEST)
                && let Err(err) = result
            {
                return Err(err);
            }
            return Err(Error::conflict("The run no longer owns this receipt."));
        };
        if !allowed {
            return Err(Error::forbidden("Access to this result was withdrawn."));
        }
        visible = recorded;
    }
    let result = result?;
    let mut content = if super::visual::observation(operation) {
        super::continuation::computer(operation, input, &result);
        super::visual::content(result, operation)?
    } else {
        let result = if policy == Policy::Report {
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
        if visible {
            crate::mira::history::work::remember(
                principal, rid, operation, &result, &text,
            );
        }
        vec![Content::Text(text)]
    };
    super::continuation::record(operation, &mut content);
    Ok(content)
}

/// A tool call the provider ran itself, such as its own web search.
pub(in crate::mira) struct Native<'a> {
    /// Identifies the call within this provider turn.
    pub id: &'a str,
    pub tool: &'a str,
    /// `running`, `succeeded`, `failed` or `rejected`.
    pub state: &'a str,
    /// What the run's activity shows of it.
    pub record: Value,
}

/// Save a call the provider ran itself among the run's receipts, once. Only an operator's
/// own run that still works on `turn` keeps one.
pub(in crate::mira) async fn receipt(
    pool: &PgPool,
    claim: &Claim,
    turn: &str,
    call: Native<'_>,
) -> Result<(), Error> {
    let hash = crate::mira::turns::fingerprint(&[turn, call.id])?;
    // A completion can stand alone. A late start or replay can never replace a
    // terminal result. Match the native input hash as well as the call id.
    sqlx::query("INSERT INTO mira_tool_receipts AS t(id,run_id,call_id,tool,read_only,input_hash,state,command_record,finished_at)
        SELECT $1,r.id,'provider:'||$2,$8,$8 IN ('web_search','web_open','web_find','image_view'),$2,$9,$3,CASE WHEN $9<>'running' THEN clock_timestamp() END
        FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
        WHERE r.id=$4 AND r.owner=$5 AND r.manual AND r.automation_id IS NULL AND r.state='running'
            AND NOT r.cancel_requested AND r.provider_turn=$6 AND r.lease_token=$7 AND r.lease_expires_at>clock_timestamp()
            AND c.deleted_at IS NULL AND c.archived_at IS NULL FOR SHARE OF c,r
        ON CONFLICT(run_id,call_id) DO UPDATE SET state=excluded.state,tool=excluded.tool,
            command_record=excluded.command_record,finished_at=excluded.finished_at
        WHERE t.input_hash=excluded.input_hash AND t.state='running'
          AND t.tool IN ('web_search','web_open','web_find','image_view')
          AND (excluded.tool=t.tool OR (t.tool='web_search' AND excluded.tool IN ('web_open','web_find')))
          AND (excluded.state<>'running' OR t.command_record->>'text'='Web search')")
        .bind(Uuid::now_v7()).bind(hash).bind(call.record).bind(claim.id).bind(&claim.owner).bind(turn)
        .bind(claim.token).bind(call.tool).bind(call.state).execute(pool).await?;
    Ok(())
}
