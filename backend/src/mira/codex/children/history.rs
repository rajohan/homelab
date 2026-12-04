use super::{Children, invalid};
use crate::Error;
use crate::mira::codex::Connection;
use serde_json::{Value, json};
use std::collections::{HashSet, VecDeque};
use uuid::Uuid;

pub(super) fn message(turn: &str, item: &Value, position: i32) -> Option<Value> {
    let id = item["id"]
        .as_str()
        .filter(|id| !id.is_empty() && id.len() <= 512)?;
    let (role, text) = match item["type"].as_str()? {
        "userMessage" => (
            "user",
            item["content"]
                .as_array()?
                .iter()
                .filter(|p| p["type"] == "text")
                .filter_map(|p| p["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        "agentMessage" => ("assistant", item["text"].as_str()?.to_owned()),
        _ => return None,
    };
    if text.trim().is_empty() {
        return None;
    }
    Some(
        json!({"id":Uuid::now_v7(),"turn":turn,"item":id,"position":position,"role":role,"content":text}),
    )
}

struct Page {
    rows: Vec<Value>,
    cursor: Option<String>,
}
async fn page(
    rpc: &mut Connection,
    pending: &mut VecDeque<Value>,
    method: &str,
    mut params: Value,
    cursor: Option<&str>,
    seen: &mut HashSet<String>,
) -> Result<Page, Error> {
    params["cursor"] = json!(cursor);
    let mut result = rpc
        .in_turn(method, params, pending)
        .await?
        .ok_or_else(invalid)?;
    let Value::Array(rows) = result["data"].take() else {
        return Err(invalid());
    };
    let cursor = match result.get("nextCursor") {
        None | Some(Value::Null) => None,
        Some(Value::String(s))
            if !s.is_empty() && s.len() <= 4096 && seen.insert(s.clone()) =>
        {
            Some(s.clone())
        }
        _ => return Err(invalid()),
    };
    Ok(Page { rows, cursor })
}

impl Children<'_> {
    async fn receipt(
        &self,
        rpc: &mut Connection,
        pending: &mut VecDeque<Value>,
        child: Uuid,
        turn: &str,
        entry: &Value,
    ) -> Result<(), Error> {
        let item = &entry["item"];
        if !matches!(
            item["type"].as_str(),
            Some("webSearch" | "commandExecution" | "fileChange")
        ) {
            return Ok(());
        }
        let Some(id) = item["id"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 256)
        else {
            return Ok(());
        };
        let key = Some((child, turn));
        let details;
        let actual = if entry["outputDeferred"] == true
            && item["type"] == "commandExecution"
        {
            let hash = super::super::activity::identity(self.turn, id, key)?;
            let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM mira_tool_receipts WHERE run_id=$1 AND call_id='provider:'||$2 AND agent_thread_id=$3)")
                .bind(self.claim.id).bind(hash).bind(child).fetch_one(self.pool).await?;
            if exists {
                return Ok(());
            }
            details = rpc
                .in_turn(
                    "thread/items/read",
                    json!({"threadId":child,"turnId":turn,"itemIds":[id]}),
                    pending,
                )
                .await?
                .ok_or_else(invalid)?;
            let Some([full]) = details["data"].as_array().map(Vec::as_slice) else {
                return Err(invalid());
            };
            if full["turnId"] != turn
                || full["item"]["id"] != id
                || full["item"]["type"] != item["type"]
                || full["outputDeferred"] == true
            {
                return Err(invalid());
            }
            &full["item"]
        } else {
            item
        };
        super::super::activity::save(self.pool, self.claim, self.turn, actual, key)
            .await?;
        Ok(())
    }
    /// Recover public messages with Codex's canonical positions, including messages missed before attachment.
    pub(super) async fn recover(
        &mut self,
        rpc: &mut Connection,
        pending: &mut VecDeque<Value>,
        child: Uuid,
    ) -> Result<(), Error> {
        let mut seen = HashSet::new();
        let mut cursor = None;
        loop {
            let entries=page(rpc,pending,"thread/turns/list",json!({"threadId":child,"limit":50,"itemsView":"notLoaded","sortDirection":"asc"}),cursor.as_deref(),&mut seen).await?;
            for turn in entries.rows {
                let Some(id) = turn["id"]
                    .as_str()
                    .filter(|id| !id.is_empty() && id.len() <= 512)
                else {
                    return Err(invalid());
                };
                if id == self.turn
                    || turn["rootTurnId"] != self.turn
                    || self.recovered.contains(&(child, id.to_owned()))
                {
                    continue;
                }
                let mut item_cursor = None;
                let mut seen_items = HashSet::new();
                let mut position = 0i32;
                loop {
                    let items=page(rpc,pending,"thread/items/list",json!({"threadId":child,"turnId":id,"limit":50,"sortDirection":"asc","deferOutput":{"commandExecution":true,"mcpToolCall":true}}),item_cursor.as_deref(),&mut seen_items).await?;
                    let mut batch = Vec::new();
                    for entry in items.rows {
                        if entry["turnId"] != id {
                            return Err(invalid());
                        }
                        if let Some(value) = message(id, &entry["item"], position) {
                            batch.push(value)
                        } else {
                            self.receipt(rpc, pending, child, id, &entry).await?;
                        }
                        position = position.checked_add(1).ok_or_else(invalid)?;
                    }
                    self.messages(child, batch).await?;
                    item_cursor = items.cursor;
                    if item_cursor.is_none() {
                        break;
                    }
                }
                if position > 0
                    && matches!(
                        turn["status"].as_str(),
                        Some("completed" | "interrupted" | "failed")
                    )
                {
                    self.recovered.insert((child, id.into()));
                }
            }
            cursor = entries.cursor;
            if cursor.is_none() {
                return Ok(());
            }
        }
    }
}
