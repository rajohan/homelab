use super::{Connection, Reply, Runtime};
use crate::{
    Error,
    mira::{
        authority::RunPrincipal,
        executor::leases::{Claim, Outcome},
    },
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::{HashSet, VecDeque},
    time::{Duration, Instant},
};

use super::threads::{Session, TOOL_NAMESPACE};
use crate::mira::runtime::{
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
        let principal = RunPrincipal::load(pool, claim.id, claim.token).await?;
        let packages = crate::mira::runtime::skills::permitted(pool, &principal).await?;
        let catalog = crate::mira::runtime::skills::catalog(&packages);
        let command = self.config.command.clone();
        let installed = tokio::task::spawn_blocking(move || {
            super::Installed::verify(&command, packages)
        })
        .await
        .map_err(|_| super::invalid_skills())??;
        // A run that may change code works in the Main checkout through Mira's checkout
        // tools, which Codex is offered while the run has one.
        let workspace =
            crate::mira::runtime::workspace::Worktree::for_run(pool, claim, &principal)
                .await?;
        let (mut rpc, skills) = self.connect_with(&installed).await?;
        rpc.image_frames = principal.manual_activity()
            && claim.kind == "chat"
            && !principal.delegated()
            && super::generated::configured();
        let skills = Skills {
            catalog: catalog.as_deref(),
            selections: &skills,
        };
        let outcome = crate::mira::runtime::workspace::CURRENT
            .scope(
                workspace.clone(),
                self.run_turn(&mut rpc, pool, claim, &principal, &skills, reply),
            )
            .await;
        if rpc.close().await.is_err() {
            tracing::warn!("Codex did not shut down cleanly after the run");
        }
        if let Some(w) = workspace
            && w.release().await.is_err()
        {
            tracing::warn!("Main did not confirm workspace cleanup for the run");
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
        // Codex makes images itself, so the tool that asks it to is not offered here.
        let tools = tools::offered(claim, principal)
            .filter(|tool| tool.name != super::images::TOOL)
            .map(|tool| json!({
                "type": "function", "name": tool.name, "description": tool.description,
                "inputSchema": tool.input_schema, "deferLoading": true
            })).collect();
        let mut instructions = crate::mira::runtime::input::task(claim)?;
        if let Some(catalog) = skills.catalog {
            instructions.push('\n');
            instructions.push_str(catalog);
        }
        let skills = skills.selections;
        let session = Session::take(pool, claim).await?;
        if claim.images && principal.allows("mira_computer_observe") {
            instructions.push_str("\nWhen the operator requests computer assistance, obtain a fresh screen observation. Local sharing alone does not request work. Call mira_live_assistance_finish when the task ends or the operator asks you to stop.");
        }
        let spec = super::threads::Spec::new(
            self,
            claim,
            principal,
            &instructions,
            skills,
            tools,
            crate::mira::runtime::input::context_limit(pool, claim).await?,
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
                async |request: &str| self.summarize(&claim.model, request).await,
            )
            .await?;
        }
        let mut prepared: super::ClaimInput = crate::mira::runtime::input::prepare(
            pool,
            &self.config.codex_home,
            claim,
            principal,
            resumed.is_none(),
        )
        .await?
        .into();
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
        let mut input = json!(prepared.items);
        let mut assistance = Assistance::default();
        loop {
            let mut params = json!({
                "threadId":thread,"summary":"auto","input":input,
                "environments":[{"environmentId":"local","cwd":workspace,"runtimeWorkspaceRoots":[workspace]}],
                "approvalPolicy":"untrusted",
                "sandboxPolicy":{"type":"readOnly","networkAccess":false},
            });
            for key in ["effort", "serviceTier"] {
                if let Some(value) = claim.settings[key].as_str() {
                    params[key] = json!(value);
                }
            }
            let (started, early) = rpc.start_turn(params).await?;
            let turn = field(&started["turn"], "id")?;
            claim.started(pool, turn).await?;
            let mut images = super::history::Images::default();
            let outcome = ActiveTurn {
                images: &mut images,
                assistance: &mut assistance,
                thread: &thread,
                home: &self.config.codex_home,
                skills,
                turn,
                early,
            }
            .drive(rpc, pool, claim, principal, reply)
            .await?;
            let continue_visual = images.due()
                && !assistance.finished
                && matches!(outcome, Outcome::Completed);
            if continue_visual {
                let (text, parts) = reply.snapshot();
                claim.checkpoint(pool, &text, &parts).await?;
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
                input = json!([{"type":"text","text":"Continue the same task after context maintenance. Preserve verified progress and decisions. Obtain a fresh observation before more screen input.","text_elements":[]}]);
                continue;
            }
            if assistance.observed
                && !assistance.finished
                && matches!(outcome, Outcome::Completed)
                && crate::companion::model::continue_assistance(pool, principal).await?
            {
                let (text, parts) = reply.snapshot();
                claim.checkpoint(pool, &text, &parts).await?;
                input = json!([{"type":"text","text":"Continue the requested computer assistance with a fresh observation. Give a reply only when useful. Finish assistance once the requested work ends.","text_elements":[]}]);
                continue;
            }
            return Ok(outcome);
        }
    }
}

/// The installed skills of a run: what its instructions list, and the ones Codex
/// discovered, by the names it selects them by.
struct Skills<'a> {
    catalog: Option<&'a str>,
    selections: &'a super::Selections,
}

#[derive(Default)]
struct Assistance {
    observed: bool,
    finished: bool,
}
struct ActiveTurn<'a> {
    home: &'a std::path::Path,
    assistance: &'a mut Assistance,
    images: &'a mut super::history::Images,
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
        let start_part = reply.parts_len();
        let mut ledger = tools::Ledger::default();
        let mut provider_items = 0;
        let mut generated = HashSet::new();
        let mut progress = Progress::default();
        let mut checkpoint = Instant::now();
        let mut edits = tokio::time::interval(Duration::from_secs(2));
        edits.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let interactive = matches!(claim.kind.as_str(), "chat" | "task");
        let mut steering: Option<super::steering::Pending> = None;
        let mut finished = None;
        loop {
            let frame = if let Some(frame) = self.early.pop_front() {
                frame
            } else if let Some(sent) = &steering {
                tokio::time::timeout_at(sent.deadline, rpc.receive())
                    .await
                    .map_err(|_| {
                        Error::conflict("Codex did not acknowledge the operator update.")
                    })??
            } else {
                tokio::select! {
                    result = rpc.receive() => result?,
                    _ = edits.tick(), if interactive => {
                        progress.flush(pool, claim, turn).await?;
                        steering = super::steering::Pending::send(rpc, pool, claim, thread, turn, self.skills).await?;
                        continue;
                    }
                }
            };
            if frame.get("method").is_none() {
                let sent = steering.take().ok_or_else(invalid)?;
                sent.accept(rpc, pool, claim, turn, frame).await?;
                if let Some(outcome) = finished {
                    return Ok(outcome);
                }
                continue;
            }
            let method = frame["method"].as_str().ok_or_else(invalid)?;
            let p = &frame["params"];
            if interactive
                && finished.is_none()
                && frame.get("id").is_none()
                && p["threadId"] == thread
                && p["turnId"] == turn
            {
                super::progress::observe(&mut progress, pool, claim, turn, method, p)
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
                        let result = if self.images.due()
                            && crate::mcp::operation(tool)
                                .is_some_and(crate::mira::runtime::visual::observation)
                        {
                            Err(Error::precondition(
                                "Finish this turn to compact the previous observations. A new observation can then be obtained.",
                            ))
                        } else if let Err(refused) = ledger.admit(&call) {
                            Err(refused)
                        } else {
                            if interactive {
                                progress
                                    .calling(pool, claim, turn, principal, tool)
                                    .await?;
                            }
                            tools::call(
                                pool,
                                claim,
                                principal,
                                turn,
                                Invocation {
                                    id: &call,
                                    tool,
                                    arguments: &p["arguments"],
                                },
                            )
                            .await
                        };
                        let (success, mut items) = match result {
                            Ok(v) => (true, v.into_iter().map(super::item).collect()),
                            Err(e) => {
                                (false, vec![json!({"type":"inputText","text":e.1})])
                            }
                        };
                        if success {
                            match tool {
                                "mira_computer_observe" => {
                                    self.assistance.observed = true
                                }
                                "mira_live_assistance_finish" => {
                                    self.assistance.finished = true
                                }
                                _ => (),
                            }
                            for item in &items {
                                self.images.add(item);
                            }
                            if self.images.due() {
                                items.push(json!({"type":"inputText","text":"Finish this turn with verified progress and remaining work. The host will compact the observations and continue automatically."}));
                            }
                        }
                        json!({"id":id,"result":{"success":success,"contentItems":items}})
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
                && method == "item/completed"
                && p["threadId"] == thread
                && p["turnId"] == turn
                && provider_items < 16_384
                && super::activity::save(pool, claim, turn, &p["item"]).await?
            {
                provider_items += 1;
            } else if finished.is_none()
                && let Some(outcome) =
                    notification(reply, start_part, thread, turn, method, p)?
            {
                progress.flush(pool, claim, turn).await?;
                if steering.is_none() {
                    return Ok(outcome);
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
        }
    }
}
pub(super) fn notification(
    reply: &mut Reply,
    start_part: usize,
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
            Some("completed") if reply.verified_from(start_part) => {
                Ok(Some(Outcome::Completed))
            }
            Some("completed") => Ok(Some(Outcome::Unknown)),
            Some("interrupted") => Ok(Some(Outcome::Stopped)),
            Some("failed") => Ok(Some(Outcome::Failed)),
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
        }
    }
    Ok(None)
}
