//! The summary a long conversation is compacted into before a thread is rebuilt from the
//! dashboard's record: one turn in a thread of its own, without tools or a stored history.
use super::{Runtime, threads};
use crate::{Error, mira::runtime::input::COMPACTION};
use serde_json::json;
use std::time::Duration;
use tokio::time::timeout;

fn failed() -> Error {
    Error::precondition("Codex could not summarize the conversation.")
}

impl Runtime {
    pub(super) async fn summarize(
        &self,
        model: &str,
        request: &str,
    ) -> Result<String, Error> {
        let mut rpc = self.connect().await?;
        let written = timeout(
            Duration::from_secs(180),
            self.write(&mut rpc, model, request),
        )
        .await
        .unwrap_or_else(|_| Err(failed()));
        if rpc.close().await.is_err() {
            tracing::warn!("Codex did not shut down cleanly after summarizing");
        }
        written
    }

    async fn write(
        &self,
        rpc: &mut super::transport::Connection,
        model: &str,
        request: &str,
    ) -> Result<String, Error> {
        let workspace = &self.config.workspace;
        let started = rpc
            .request(
                "thread/start",
                json!({
                    "model":model,"cwd":workspace,"sandbox":"read-only",
                    "approvalPolicy":"untrusted","developerInstructions":COMPACTION,
                    "config":{"web_search":"disabled","features.image_generation":false,
                        "features.sleep_tool":false,"features.multi_agent":false,
                        "features.multi_agent_v2":false,
                        "features.multi_agent_v2_dynamic_tools":false},
                    "dynamicTools":[],"allowProviderModelFallback":false,"ephemeral":true,
                }),
            )
            .await?;
        let thread = threads::validate(&started, workspace, true)?;
        let (started, mut early) = rpc
            .start_turn(json!({
                "threadId":thread,"summary":"auto",
                "input":[{"type":"text","text":request}],
                "environments":[{"environmentId":"local","cwd":workspace,
                    "runtimeWorkspaceRoots":[workspace]}],
                "approvalPolicy":"untrusted",
                "sandboxPolicy":{"type":"readOnly","networkAccess":false},
            }))
            .await?;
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
            } else if method == "item/completed"
                && params["turnId"] == turn
                && params["item"]["type"] == "agentMessage"
                && params["item"]["phase"] != "commentary"
            {
                // The last message of the turn is the summary.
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
