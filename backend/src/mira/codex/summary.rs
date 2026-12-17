//! A single ephemeral request for summary or review, without tools or stored history.
use super::{Runtime, threads};
use crate::Error;
use serde_json::json;
use std::time::Duration;
use tokio::time::timeout;

fn failed() -> Error {
    Error::precondition("Codex did not complete the private request.")
}

impl Runtime {
    pub(super) async fn isolated(
        &self,
        model: &str,
        instructions: &str,
        request: &str,
    ) -> Result<String, Error> {
        let mut rpc = self.connect().await?;
        let written = timeout(
            Duration::from_secs(180),
            self.write(&mut rpc, model, instructions, request),
        )
        .await
        .unwrap_or_else(|_| Err(failed()));
        if rpc.close().await.is_err() {
            tracing::warn!("Codex did not shut down cleanly after the private request");
        }
        written
    }

    async fn write(
        &self,
        rpc: &mut super::transport::Connection,
        model: &str,
        instructions: &str,
        request: &str,
    ) -> Result<String, Error> {
        let workspace = &self.config.workspace;
        let thread =
            threads::ephemeral(rpc, workspace, model, instructions, false).await?;
        let mut params =
            threads::turn(workspace, &thread, json!([{"type":"text","text":request}]));
        params["summary"] = json!("auto");
        let (started, mut early) = rpc.start_turn(params).await?;
        let turn = started["turn"]["id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or_else(failed)?
            .to_owned();
        let mut written = String::new();
        loop {
            let frame = match early.pop_front() {
                Some(frame) => frame,
                None => rpc.receive().await?,
            };
            let params = &frame["params"];
            let Some(method) = frame["method"].as_str() else {
                continue;
            };
            if let Some(id) = frame.get("id") {
                rpc.send(json!({"id":id,"error":{"code":-32601,
                    "message":"This request is unavailable for this turn."}}))
                    .await?;
            } else if params["threadId"] != thread {
                continue;
            } else if method == "item/completed"
                && params["turnId"] == turn
                && params["item"]["type"] == "agentMessage"
                && params["item"]["phase"] != "commentary"
            {
                // Only the final message is the result.
                written = params["item"]["text"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
            } else if method == "turn/completed" && params["turn"]["id"] == turn {
                return match params["turn"]["status"].as_str() {
                    Some("completed") if !written.trim().is_empty() => Ok(written),
                    Some("inProgress") => continue,
                    _ => Err(failed()),
                };
            }
        }
    }
}
