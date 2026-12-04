mod history;
mod store;

use super::{Connection, same_path, threads};
use crate::{
    Error,
    mira::{activity::record, executor::leases::Claim},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::Path,
};
use uuid::Uuid;

fn invalid() -> Error {
    Error::precondition("Codex returned an unexpected subagent session.")
}

#[derive(Default)]
struct Update<'a> {
    name: Option<&'a str>,
    model: Option<&'a str>,
    effort: Option<&'a str>,
    state: Option<&'a str>,
    assignment: Option<&'a str>,
    reply: Option<&'a str>,
}

#[derive(Default)]
struct Collaboration {
    assignment: Option<String>,
    reply: Option<String>,
    failed: bool,
}
impl Collaboration {
    fn update(&self) -> Update<'_> {
        Update {
            assignment: self.assignment.as_deref(),
            reply: self.reply.as_deref(),
            state: self.failed.then_some("failed"),
            ..Default::default()
        }
    }
}
#[derive(Default)]
struct Child {
    active: bool,
    attached: bool,
    turns: HashSet<String>,
}

pub(super) struct Children<'a> {
    pool: &'a PgPool,
    claim: &'a Claim,
    parent: &'a str,
    turn: &'a str,
    workspace: &'a Path,
    remote: Option<String>,
    children: HashMap<Uuid, Child>,
    pending: HashMap<Uuid, Collaboration>,
    recovered: HashSet<(Uuid, String)>,
}

fn short(v: &Value, limit: usize) -> Option<&str> {
    v.as_str()
        .filter(|s| !s.trim().is_empty())
        .map(|s| record::prefix(s, limit).0)
}
impl<'a> Children<'a> {
    pub(super) fn new(
        pool: &'a PgPool,
        claim: &'a Claim,
        parent: &'a str,
        turn: &'a str,
        workspace: &'a Path,
    ) -> Self {
        Self {
            pool,
            claim,
            parent,
            turn,
            workspace,
            remote: super::worktree::CURRENT
                .try_with(|s| s.as_ref().filter(|w| w.active()).map(|w| w.id()))
                .ok()
                .flatten(),
            children: Default::default(),
            pending: Default::default(),
            recovered: Default::default(),
        }
    }

    async fn attach(
        &mut self,
        rpc: &mut Connection,
        frames: &mut VecDeque<Value>,
        id: Uuid,
    ) -> Result<(), Error> {
        let Some(result) = rpc
            .in_turn(
                "thread/resume",
                json!({"threadId":id,"excludeTurns":true}),
                frames,
            )
            .await?
        else {
            return Ok(());
        };
        let child = &result["thread"];
        if child["parentThreadId"] != self.parent
            || threads::validate_bound(
                &result,
                self.workspace,
                child["ephemeral"].as_bool().ok_or_else(invalid)?,
                self.remote
                    .as_deref()
                    .map_or(threads::Binding::Local, threads::Binding::CheckoutChild),
            )? != id.to_string()
        {
            return Err(invalid());
        }
        self.children.get_mut(&id).ok_or_else(invalid)?.attached = true;
        Ok(())
    }
    pub(super) async fn retry_attachments(
        &mut self,
        rpc: &mut Connection,
        frames: &mut VecDeque<Value>,
    ) -> Result<(), Error> {
        let waiting = self
            .children
            .iter()
            .filter_map(|(&id, c)| (c.active && !c.attached).then_some(id))
            .collect::<Vec<_>>();
        for id in waiting {
            self.attach(rpc, frames, id).await?;
        }
        Ok(())
    }
    async fn collaborate(&mut self, item: &Value) -> Result<(), Error> {
        if item["senderThreadId"] != self.parent {
            return Ok(());
        }
        let Some(ids) = item["receiverThreadIds"].as_array() else {
            return Ok(());
        };
        for key in ids.iter().filter_map(Value::as_str) {
            let Ok(id) = Uuid::parse_str(key) else {
                continue;
            };
            if key == self.parent {
                continue;
            }
            let state = &item["agentsStates"][key];
            let assignment =
                matches!(item["tool"].as_str(), Some("spawnAgent" | "followupTask"))
                    .then(|| short(&item["prompt"], 8000))
                    .flatten();
            let reply = short(&state["message"], 32000);
            let failed = state["status"] == "errored";
            if assignment.is_none() && reply.is_none() && !failed {
                continue;
            }
            if let Some(child) = self.children.get_mut(&id) {
                if failed {
                    child.active = false;
                }
                self.update(
                    id,
                    Update {
                        assignment,
                        reply,
                        state: failed.then_some("failed"),
                        ..Default::default()
                    },
                    false,
                )
                .await?;
            } else if self.pending.len() < 64 || self.pending.contains_key(&id) {
                let entry = self.pending.entry(id).or_default();
                if entry.assignment.is_none() {
                    entry.assignment = assignment.map(str::to_owned)
                }
                if let Some(reply) = reply {
                    entry.reply = Some(reply.into())
                }
                entry.failed |= failed;
            }
        }
        Ok(())
    }
    async fn lifecycle(
        &mut self,
        rpc: &mut Connection,
        frames: &mut VecDeque<Value>,
        method: &str,
        item: &Value,
    ) -> Result<(), Error> {
        let Some(key) = item["agentThreadId"].as_str() else {
            return Ok(());
        };
        let Ok(id) = Uuid::parse_str(key) else {
            return Ok(());
        };
        if key == self.parent {
            return Ok(());
        }
        let Some(kind @ ("started" | "interacted" | "completed" | "interrupted")) =
            item["kind"].as_str()
        else {
            return Ok(());
        };
        let register = !self.children.contains_key(&id);
        if register {
            if kind != "started" {
                return Ok(());
            }
            let metadata = rpc
                .in_turn(
                    "thread/read",
                    json!({"threadId":id,"includeTurns":false}),
                    frames,
                )
                .await?
                .ok_or_else(invalid)?;
            let child = &metadata["thread"];
            if child["id"] != key
                || child["parentThreadId"] != self.parent
                || child["modelProvider"] != "openai"
                || !match &self.remote {
                    Some(_) => child["cwd"] == super::worktree::ROOT,
                    None => same_path(&child["cwd"], self.workspace),
                }
            {
                return Err(invalid());
            }
            self.children.insert(id, Child::default());
        }
        let child = self.children.get_mut(&id).ok_or_else(invalid)?;
        let state = match kind {
            "started" if !register && !child.active => None,
            "started" | "interacted" => {
                child.active = true;
                Some("running")
            }
            _ => {
                child.active = false;
                Some(kind)
            }
        };
        let name = item["agentPath"]
            .as_str()
            .and_then(|s| s.rsplit('/').find(|part| !part.is_empty()))
            .map(|s| record::prefix(s, 160).0);
        self.update(
            id,
            Update {
                name,
                model: short(&item["model"], 128),
                effort: short(&item["reasoningEffort"], 32),
                state,
                ..Default::default()
            },
            register,
        )
        .await?;
        if let Some(waiting) = self.pending.remove(&id) {
            if waiting.failed {
                self.children.get_mut(&id).ok_or_else(invalid)?.active = false;
            }
            self.update(id, waiting.update(), false).await?;
        }
        if register {
            self.attach(rpc, frames, id).await?;
        }
        if method == "item/completed" && matches!(kind, "completed" | "interrupted") {
            self.recover(rpc, frames, id).await?;
        }
        Ok(())
    }
    pub(super) async fn observe(
        &mut self,
        rpc: &mut Connection,
        frames: &mut VecDeque<Value>,
        method: &str,
        p: &Value,
    ) -> Result<(), Error> {
        if p["threadId"] == self.parent {
            if p["turnId"] == self.turn
                && matches!(method, "item/started" | "item/completed")
            {
                let item = &p["item"];
                match item["type"].as_str() {
                    Some("subAgentActivity") => {
                        self.lifecycle(rpc, frames, method, item).await?
                    }
                    Some("collabAgentToolCall") if method == "item/completed" => {
                        self.collaborate(item).await?
                    }
                    _ => (),
                }
            }
        } else if let Some(id) =
            p["threadId"].as_str().and_then(|s| Uuid::parse_str(s).ok())
            && let Some(child) = self.children.get_mut(&id)
        {
            if method == "turn/started"
                && p["turn"]["rootTurnId"] == self.turn
                && let Some(turn) = p["turn"]["id"]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 512)
                && turn != self.turn
            {
                child.turns.insert(turn.to_owned());
            } else if method == "item/completed"
                && let Some(turn) = p["turnId"].as_str()
                && matches!(
                    p["item"]["type"].as_str(),
                    Some(
                        "userMessage"
                            | "agentMessage"
                            | "commandExecution"
                            | "fileChange"
                            | "webSearch"
                    )
                )
            {
                if !child.turns.contains(turn) {
                    let Some(latest) = Self::latest(rpc, frames, id).await? else {
                        return Ok(());
                    };
                    if latest["id"] != turn
                        || latest["rootTurnId"] != self.turn
                        || turn == self.turn
                    {
                        return Ok(());
                    }
                    child.turns.insert(turn.to_owned());
                }
                if let Some(message) = history::message(turn, &p["item"], i32::MAX) {
                    self.messages(id, vec![message]).await?;
                }
                super::activity::save(
                    self.pool,
                    self.claim,
                    self.turn,
                    &p["item"],
                    Some((id, turn)),
                )
                .await?;
            }
        }
        Ok(())
    }

    /// Each host read must still belong to a running turn of this exact delegation.
    pub(super) async fn caller(
        &mut self,
        rpc: &mut Connection,
        frames: &mut VecDeque<Value>,
        p: &Value,
    ) -> Result<Option<Uuid>, Error> {
        let Some(id) = p["threadId"].as_str().and_then(|s| Uuid::parse_str(s).ok())
        else {
            return Ok(None);
        };
        let Some(child) = self.children.get(&id).filter(|child| child.active) else {
            return Ok(None);
        };
        if !child.attached {
            self.attach(rpc, frames, id).await?;
            if !self.children[&id].attached {
                return Ok(None);
            }
        }
        let Some(latest) = Self::latest(rpc, frames, id).await? else {
            return Ok(None);
        };
        Ok((latest["id"].is_string()
            && latest["id"] == p["turnId"]
            && latest["id"] != self.turn
            && latest["rootTurnId"] == self.turn
            && latest["status"] == "inProgress")
            .then_some(id))
    }
    async fn latest(
        rpc: &mut Connection,
        frames: &mut VecDeque<Value>,
        id: Uuid,
    ) -> Result<Option<Value>, Error> {
        let mut result=rpc.in_turn("thread/turns/list",json!({"threadId":id,"limit":1,"itemsView":"notLoaded","sortDirection":"desc"}),frames).await?.ok_or_else(invalid)?;
        match result["data"]
            .as_array_mut()
            .ok_or_else(invalid)?
            .as_mut_slice()
        {
            [] => Ok(None),
            [turn] => Ok(Some(turn.take())),
            _ => Err(invalid()),
        }
    }
    pub(super) async fn finish(
        &mut self,
        rpc: &mut Connection,
        frames: &mut VecDeque<Value>,
    ) -> Result<(), Error> {
        for id in self.children.keys().copied().collect::<Vec<_>>() {
            self.recover(rpc, frames, id).await?;
        }
        Ok(())
    }
}
