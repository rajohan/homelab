use super::{Connection, Reply, Runtime};
use crate::{
    Error,
    mira::{
        authority::RunPrincipal,
        executor::leases::{Claim, Outcome},
    },
};
use futures_util::{StreamExt, stream::FuturesUnordered};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::{HashSet, VecDeque},
    time::{Duration, Instant},
};

use super::threads::{Session, TOOL_NAMESPACE};
use crate::mira::runtime::{
    Unavailable, continuation,
    progress::Progress,
    tools::{self, Invocation},
};
fn invalid() -> Error {
    Error::precondition("Codex returned an unexpected report session.")
}
fn field<'a>(v: &'a Value, key: &str) -> Result<&'a str, Error> {
    v[key]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 512)
        .ok_or_else(invalid)
}

impl Runtime {
    pub(in crate::mira) async fn report(
        &self,
        pool: &PgPool,
        claim: &Claim,
        reply: &mut Reply,
    ) -> Result<Outcome, Error> {
        let principal = RunPrincipal::load(pool, claim).await?;
        let packages = if claim.peer.is_some() {
            Vec::new()
        } else {
            crate::mira::runtime::skills::permitted(pool, &principal).await?
        };
        let catalog = crate::mira::runtime::skills::catalog(&packages);
        let command = self.config.command.clone();
        let installed = tokio::task::spawn_blocking(move || {
            super::Installed::verify(&command, packages)
        })
        .await
        .map_err(|_| super::invalid_skills())??;
        let (mut rpc, skills) = match self.connect_with(&installed).await {
            Ok(connected) => connected,
            Err(error) => {
                reply.unavailable = Some(Unavailable::Failed);
                return Err(error);
            }
        };
        rpc.image_frames = principal.manual_activity()
            && claim.kind == "chat"
            && !principal.delegated()
            && super::generated::configured();
        let skills = Skills {
            catalog: catalog.as_deref(),
            selections: &skills,
        };
        let outcome = continuation::scope(
            self.run_turn(&mut rpc, pool, claim, &principal, &skills, reply),
        )
        .await;
        // Codex refusing the account, or its connection failing, is the provider's doing
        // rather than the work's.
        if outcome.as_ref().is_err_and(|error| {
            reply.unavailable.is_none()
                && (rpc.authentication_failed || super::transport::failed(error))
        }) {
            reply.unavailable = Some(if rpc.authentication_failed {
                Unavailable::SignedOut
            } else {
                Unavailable::Failed
            });
        }
        if rpc.close().await.is_err() {
            tracing::warn!("Codex did not shut down cleanly after the run");
        }
        outcome
    }

    async fn run_turn(
        &self,
        rpc: &mut Connection,
        pool: &PgPool,
        claim: &Claim,
        principal: &RunPrincipal,
        skills: &Skills<'_>,
        reply: &mut Reply,
    ) -> Result<Outcome, Error> {
        // Keep the dashboard question card visible alongside provider-native tools.
        // Codex makes images itself, so the tool that asks it to is not offered here.
        let tools = tools::offered(claim, principal)
            .filter(|tool| tool.name != super::images::TOOL)
            .map(|tool| json!({
                "type": "function", "name": tool.name, "description": tool.description,
                "inputSchema": tool.input_schema, "deferLoading": tool.name != "mira_request_user_input"
            })).collect();
        let mut instructions = crate::mira::runtime::input::task(claim, principal)?;
        if let Some(catalog) = skills.catalog {
            instructions.push('\n');
            instructions.push_str(catalog);
        }
        let skills = skills.selections;
        let session = Session::take(pool, claim).await?;
        if claim.images && principal.allows("mira_computer_observe") {
            instructions.push('\n');
            instructions.push_str(continuation::ASSISTANCE_POLICY);
        }
        let compact_at = crate::mira::runtime::input::context_limit(pool, claim).await?;
        let spec = super::threads::Spec::new(
            self,
            claim,
            principal,
            &instructions,
            skills,
            tools,
            compact_at,
        )?;
        let resumed = session.resume(rpc, &spec).await?;
        // A thread that starts from the dashboard's record gets the same compaction as
        // any other provider's. Afterwards Codex compacts the thread itself, at the
        // conversation's context limit when it chose one.
        if resumed.is_none() {
            crate::mira::runtime::input::compact(
                pool,
                claim,
                principal,
                async |request: &str| {
                    self.isolated(
                        &claim.model,
                        crate::mira::runtime::input::COMPACTION,
                        request,
                    )
                    .await
                },
            )
            .await?;
        }
        let mut prepared = super::ClaimInput::new(
            crate::mira::runtime::input::prepare(
                pool,
                &self.config.codex_home,
                claim,
                principal,
                resumed.is_none(),
                &mut reply.unavailable,
            )
            .await?,
        )
        .await;
        let durable = resumed.is_some()
            || spec.persistent
                && !prepared.items.iter().any(|v| v["type"] == "localImage");
        let mut thread = if let Some(thread) = resumed {
            super::maintenance::maintain(
                rpc,
                pool,
                claim,
                &spec,
                &self.config.codex_home,
                &thread,
                false,
            )
            .await?
            .unwrap_or(thread)
        } else {
            // Image inputs are transient. Never retain their pixels in a cold provider history.
            let thread = spec.start(rpc, !durable).await?;
            session
                .replace(pool, claim, durable.then_some(thread.as_str()), &spec.hash)
                .await?;
            thread
        };
        let workspace = &self.config.workspace;
        prepared
            .items
            .extend(super::native_skills::mentions(&claim.prompt, skills));
        let mut input = Value::Array(prepared.items);
        loop {
            // Codex keeps a turn's images to itself, so each turn has a budget of its own.
            continuation::dropped();
            let mut params = super::threads::turn(workspace, &thread, input);
            params["summary"] = json!("auto");
            for key in ["effort", "serviceTier"] {
                if let Some(value) = claim.settings[key].as_str() {
                    params[key] = json!(value);
                }
            }
            let (started, early) = rpc.start_turn(params).await?;
            let turn = field(&started["turn"], "id")?;
            claim.started(pool, turn).await?;
            let outcome = ActiveTurn {
                compact_at,
                thread: &thread,
                home: &self.config.codex_home,
                skills,
                turn,
                early,
            }
            .drive(rpc, pool, claim, principal, reply)
            .await?;
            let Some(mut next) =
                continuation::next(pool, claim, principal, turn, &outcome).await?
            else {
                return Ok(outcome);
            };
            let (text, parts) = reply.snapshot();
            claim.checkpoint(pool, &text, &parts).await?;
            if matches!(next, continuation::Next::Visual) {
                if durable {
                    thread = super::maintenance::maintain(
                        rpc,
                        pool,
                        claim,
                        &spec,
                        &self.config.codex_home,
                        &thread,
                        true,
                    )
                    .await?
                    .ok_or_else(super::history::invalid)?;
                } else {
                    // Ephemeral turns can be compacted in place without writing a provider history.
                    super::maintenance::compact(rpc, &thread).await?;
                }
                let Some(resume) =
                    continuation::after_visual(pool, claim, principal, turn).await?
                else {
                    return Ok(outcome);
                };
                next = resume;
            }
            input = json!([{"type":"text","text":next.text(),"text_elements":[]}]);
        }
    }
}

/// The installed skills of a run: what its instructions list, and the ones Codex
/// discovered, by the names it selects them by.
struct Skills<'a> {
    catalog: Option<&'a str>,
    selections: &'a super::Selections,
}

struct ActiveTurn<'a> {
    compact_at: Option<u64>,
    home: &'a std::path::Path,
    thread: &'a str,
    skills: &'a super::Selections,
    turn: &'a str,
    early: VecDeque<Value>,
}

impl ActiveTurn<'_> {
    async fn drive(
        mut self,
        rpc: &mut Connection,
        pool: &PgPool,
        claim: &Claim,
        principal: &RunPrincipal,
        reply: &mut Reply,
    ) -> Result<Outcome, Error> {
        let Self { thread, turn, .. } = self;
        let mut messages = TurnMessages {
            start: reply.parts_len(),
            ..TurnMessages::default()
        };
        const IN_FLIGHT: usize = 4;
        let mut ledger = tools::Ledger::default();
        let order = tools::Order::default();
        let mut calls = FuturesUnordered::new();
        let mut provider_items = HashSet::new();
        let mut generated = HashSet::new();
        let mut progress = Progress::default();
        let mut checkpoint = Instant::now();
        let mut edits = tokio::time::interval(Duration::from_secs(2));
        edits.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let interactive = matches!(claim.kind.as_str(), "chat" | "task");
        let mut steering: Option<super::steering::Pending> = None;
        let mut finished = None;
        let outcome = loop {
            // Keep receiving progress and independent requests during approvals.
            // Only this driver writes RPC replies. Bound the queued arguments
            // and never leave a detached tool running after the turn ends.
            let frame = tokio::select! {
                biased;
                Some(response) = calls.next(), if !calls.is_empty() => {
                    rpc.send(response).await?;
                    continue;
                }
                _ = edits.tick(), if interactive && steering.is_none() && self.early.is_empty() => {
                    progress.flush(pool, claim, turn).await?;
                    if reply.dirty {
                        let (text, parts) = reply.snapshot();
                        claim.checkpoint(pool, &text, &parts).await?;
                        reply.dirty = false;
                        checkpoint = Instant::now();
                    }
                    steering = super::steering::Pending::send(rpc, pool, claim, thread, turn, self.skills).await?;
                    if steering.is_some() {
                        messages.steers.insert(reply.steer_position(messages.start));
                    }
                    continue;
                }
                result = async {
                    if let Some(frame) = self.early.pop_front() {
                        Ok(frame)
                    } else if let Some(sent) = &steering {
                        tokio::time::timeout_at(sent.deadline, rpc.receive())
                            .await
                            .map_err(|_| Error::conflict("Codex did not acknowledge the operator update."))?
                    } else {
                        rpc.receive().await
                    }
                }, if calls.len() < IN_FLIGHT || steering.is_some() => result?,
            };
            if frame.get("method").is_none() {
                let sent = steering.take().ok_or_else(invalid)?;
                sent.accept(rpc, pool, claim, turn, frame).await?;
                if let Some(outcome) = finished {
                    break outcome;
                }
                continue;
            }
            let method = frame["method"].as_str().ok_or_else(invalid)?;
            let p = &frame["params"];
            if (interactive || method == "thread/tokenUsage/updated")
                && finished.is_none()
                && frame.get("id").is_none()
                && p["threadId"] == thread
                && p["turnId"] == turn
            {
                super::progress::observe(
                    &mut progress,
                    pool,
                    claim,
                    turn,
                    method,
                    p,
                    self.compact_at,
                )
                .await?;
            }
            if let Some(id) = frame.get("id") {
                if !id.is_string() && !id.is_number() {
                    return Err(invalid());
                }
                let response = match method {
                    "item/commandExecution/requestApproval"
                    | "item/fileChange/requestApproval" => {
                        json!({"id":id,"result":{"decision":"decline"}})
                    }
                    "item/permissions/requestApproval" => {
                        json!({"id":id,"result":{"permissions":{},"scope":"turn"}})
                    }
                    "item/tool/requestUserInput"
                        if finished.is_none()
                            && p["threadId"] == thread
                            && p["turnId"] == turn
                            && principal.allows("mira_request_user_input") =>
                    {
                        json!({"id":id,"error":{"code":-32601,"message":"No question was sent. Use homelab.mira_request_user_input for the dashboard question card."}})
                    }
                    "item/tool/call"
                        if finished.is_none() && p["namespace"] == TOOL_NAMESPACE =>
                    {
                        let tool = field(p, "tool")?;
                        let provider_call = field(p, "callId")?;
                        if p["threadId"] != thread || p["turnId"] != turn {
                            rpc.send(json!({"id":id,"error":{"code":-32601,"message":"This request is unavailable for this turn."}})).await?;
                            continue;
                        }
                        // A call Codex ran itself is recorded as `provider:` and its id, so
                        // an id that could read as one is escaped.
                        let call = if provider_call.starts_with("provider:")
                            || provider_call.starts_with("parent:")
                        {
                            format!("parent:{provider_call}")
                        } else {
                            provider_call.to_owned()
                        };
                        if let Err(refused) = ledger.admit(&call) {
                            rpc.send(
                                json!({"id":id,"result":{"success":false,"contentItems":[{
                                    "type":"inputText","text":refused.1
                                }]}}),
                            )
                            .await?;
                            continue;
                        }
                        // A steer acknowledgement may be behind more requests.
                        // Keep its deadline without buffering unbounded inputs.
                        if calls.len() == IN_FLIGHT {
                            rpc.send(json!({"id":id,"result":{"success":false,"contentItems":[{
                                "type":"inputText","text":"Busy accepting an operator update. This call was not started. Read the latest instructions before continuing."
                            }]}})).await?;
                            continue;
                        }
                        if interactive {
                            progress.calling(pool, claim, turn, principal, tool).await?;
                        }
                        let (order, id, tool, arguments) =
                            (&order, id.clone(), tool.to_owned(), p["arguments"].clone());
                        calls.push(async move {
                            let invocation = Invocation {
                                id: &call,
                                tool: &tool,
                                arguments: &arguments,
                            };
                            let work =
                                tools::call(pool, claim, principal, turn, invocation);
                            let result = order.run(&tool, work).await;
                            let (success, items) = match result {
                                Ok(v) => (true, v.into_iter().map(super::item).collect()),
                                Err(e) => {
                                    (false, vec![json!({"type":"inputText","text":e.1})])
                                }
                            };
                            let mut response =
                                json!({"id":id,"result":{"success":success}});
                            response["result"]["contentItems"] = Value::Array(items);
                            response
                        });
                        continue;
                    }
                    _ => {
                        json!({"id":id,"error":{"code":-32601,"message":"This request is unavailable for this turn."}})
                    }
                };
                rpc.send(response).await?;
            } else if finished.is_none()
                && rpc.image_frames
                && super::generated::frame(&frame)
                && p["threadId"] == thread
                && p["turnId"] == turn
            {
                super::generated::save(
                    pool,
                    principal,
                    self.home,
                    turn,
                    &p["item"],
                    &mut generated,
                )
                .await?;
            } else if finished.is_none()
                && interactive
                && matches!(method, "item/started" | "item/completed")
                && p["threadId"] == thread
                && p["turnId"] == turn
                && matches!(
                    p["item"]["type"].as_str(),
                    Some("webSearch" | "imageView" | "fileChange" | "commandExecution")
                )
            {
                super::activity::save(
                    pool,
                    claim,
                    turn,
                    &p["item"],
                    method == "item/completed",
                    &mut provider_items,
                )
                .await?;
            } else if finished.is_none()
                && let Some(outcome) =
                    notification(reply, &mut messages, thread, turn, method, p)?
            {
                if !calls.is_empty() {
                    // An interrupted provider can close the turn without waiting
                    // for its tool responses. Nothing may resume on a later steer.
                    calls.clear();
                    if matches!(outcome, Outcome::Completed | Outcome::Unknown) {
                        return Err(Error::conflict(
                            "Codex ended the turn with outstanding tool calls.",
                        ));
                    }
                }
                progress.flush(pool, claim, turn).await?;
                if steering.is_none() {
                    break outcome;
                }
                // A completion notification can arrive before the reply to turn/steer.
                finished = Some(outcome);
            }
            if checkpoint.elapsed() >= Duration::from_millis(400) {
                progress.flush(pool, claim, turn).await?;
                if reply.dirty {
                    let (text, parts) = reply.snapshot();
                    claim.checkpoint(pool, &text, &parts).await?;
                    reply.dirty = false;
                }
                checkpoint = Instant::now();
            }
        };
        // Only reached after every pending steer was acknowledged for this turn.
        Ok(messages.settle(reply, outcome))
    }
}
/// Whether a failed turn's error says the model could not run it, rather than that the
/// work failed: the account is out of allowance or signed out, the model is gone, or the
/// service failed. Codex names the cause in `codexErrorInfo`, as a string or as an object
/// keyed by it.
fn unavailable(error: &Value) -> Option<Unavailable> {
    let info = &error["codexErrorInfo"];
    let cause = match info.as_str() {
        Some(cause) => cause,
        None => info.as_object()?.keys().next()?,
    };
    match cause {
        "usageLimitExceeded"
        | "rateLimitExceeded"
        | "apiKeySpendLimitExceeded"
        | "projectSpendLimitExceeded"
        | "organizationSpendLimitExceeded" => Some(Unavailable::Limited),
        "unauthorized" => Some(Unavailable::SignedOut),
        "modelNotFound" => Some(Unavailable::NotOffered),
        "serverOverloaded"
        | "policyCapacityUnavailable"
        | "flexUnavailable"
        | "internalServerError"
        | "httpConnectionFailed"
        | "responseStreamConnectionFailed"
        | "responseStreamDisconnected"
        | "responseTooManyFailedAttempts" => Some(Unavailable::Failed),
        _ => None,
    }
}
#[derive(Default)]
pub(super) struct TurnMessages {
    start: usize,
    steers: HashSet<usize>,
    final_answer: Option<String>,
}
impl TurnMessages {
    fn settle(self, reply: &mut Reply, outcome: Outcome) -> Outcome {
        if matches!(outcome, Outcome::Unknown)
            && !self.steers.is_empty()
            && let Some(id) = self.final_answer
            && reply.settle_steers(self.start, &self.steers, &id)
        {
            return Outcome::Completed;
        }
        outcome
    }
}
pub(super) fn notification(
    reply: &mut Reply,
    messages: &mut TurnMessages,
    thread: &str,
    turn: &str,
    method: &str,
    p: &Value,
) -> Result<Option<Outcome>, Error> {
    if p["threadId"] != thread {
        return Ok(None);
    }
    if method == "turn/completed" && p["turn"]["id"] == turn {
        return match p["turn"]["status"].as_str() {
            Some("completed") if reply.verified_from(messages.start) => {
                Ok(Some(Outcome::Completed))
            }
            Some("completed") => Ok(Some(Outcome::Unknown)),
            Some("interrupted") => Ok(Some(Outcome::Stopped)),
            Some("failed") => {
                reply.unavailable = unavailable(&p["turn"]["error"]);
                Ok(Some(Outcome::Failed))
            }
            Some("inProgress") => Ok(None),
            _ => Err(invalid()),
        };
    }
    if p["turnId"] != turn {
        return Ok(None);
    }
    if method == "item/agentMessage/delta" {
        reply.update(
            field(p, "itemId")?,
            p["delta"].as_str().ok_or_else(invalid)?,
            false,
        )?
    } else if method == "item/completed" && p["item"]["type"] == "agentMessage" {
        let item = &p["item"];
        let id = field(item, "id")?;
        reply.update(id, item["text"].as_str().ok_or_else(invalid)?, true)?;
        if item["phase"] == "commentary" {
            reply.mark_commentary(id);
        } else if item["phase"] == "final_answer" {
            messages.final_answer = Some(id.to_owned());
        }
    }
    Ok(None)
}
