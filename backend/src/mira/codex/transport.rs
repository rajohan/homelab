use super::config::{Config, OFF, ON};
use crate::Error;
use serde_json::{Value, json};
use std::{collections::VecDeque, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout},
    time::timeout,
};

const FRAME: usize = 4 * 1024 * 1024;
pub(super) const LIMIT: Duration = Duration::from_secs(30);

fn broken() -> Error {
    Error::precondition("Mira's private Codex connection did not complete the request.")
}

/// Whether `error` is the Codex connection failing or refusing a request, rather than
/// an error of Mira's own.
pub(super) fn failed(error: &Error) -> bool {
    let expected = broken();
    error.0 == expected.0 && error.1 == expected.1
}

fn authentication_failure(error: &Value) -> bool {
    static EXPIRED: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)refresh_token_(expired|reused|invalidated)|refresh token (?:has expired|has already been used|was already used|has been revoked|was revoked)|authentication required|not (?:logged|signed) in|requires? (?:ChatGPT )?authentication|(?:HTTP|status(?: code)?)[ :]*(?:401|403)\b").unwrap()
    });
    matches!(error["code"].as_i64(), Some(401 | 403))
        || error["codexErrorInfo"] == "unauthorized"
        || error["message"]
            .as_str()
            .is_some_and(|s| EXPIRED.is_match(s))
}

/// Single-owner app-server connection. No listener, browser-supplied method or inherited service credentials.
pub(super) struct Connection {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    partial: Vec<u8>,
    pub(super) image_frames: bool,
    sequence: u64,
    pub(super) authentication_failed: bool,
}

impl Connection {
    pub(super) fn open(config: &Config) -> Result<Self, Error> {
        let mut command = config.process();
        for (features, on) in [(ON, true), (OFF, false)] {
            for f in features {
                command.arg("-c").arg(format!("features.{f}={on}"));
            }
        }
        for option in [
            "model_provider=\"openai\"",
            "web_search=\"disabled\"",
            "cli_auth_credentials_store=\"file\"",
            "project_doc_max_bytes=0",
        ] {
            command.arg("-c").arg(option);
        }
        let mut child = command
            .args(["app-server", "--listen", "stdio://"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| broken())?;
        let input = child.stdin.take().ok_or_else(broken)?;
        let output = BufReader::new(child.stdout.take().ok_or_else(broken)?);
        Ok(Self {
            child,
            input: Some(input),
            output,
            partial: Vec::new(),
            image_frames: false,
            sequence: 0,
            authentication_failed: false,
        })
    }

    pub(super) async fn send(&mut self, frame: Value) -> Result<(), Error> {
        let mut data = serde_json::to_vec(&frame)?;
        if data.len() > FRAME {
            return Err(broken());
        }
        data.push(b'\n');
        timeout(
            LIMIT,
            self.input.as_mut().ok_or_else(broken)?.write_all(&data),
        )
        .await
        .map_err(|_| broken())?
        .map_err(|_| broken())
    }

    pub(super) async fn receive(&mut self) -> Result<Value, Error> {
        loop {
            let buf = self.output.fill_buf().await.map_err(|_| broken())?;
            if buf.is_empty() {
                return Err(broken());
            }
            let newline = buf.iter().position(|b| *b == b'\n');
            let length = newline.unwrap_or(buf.len());
            let limit = if self.image_frames {
                36 * 1024 * 1024
            } else {
                FRAME
            };
            if self.partial.len() + length > limit {
                return Err(broken());
            }
            self.partial.extend_from_slice(&buf[..length]);
            self.output.consume(length + usize::from(newline.is_some()));
            if newline.is_some() {
                if self.partial.is_empty() {
                    continue;
                }
                let value: Value =
                    serde_json::from_slice(&self.partial).map_err(|_| broken())?;
                let large = self.partial.len() > FRAME;
                self.partial.clear();
                if large {
                    self.partial.shrink_to_fit();
                    if !super::generated::frame(&value) {
                        return Err(broken());
                    }
                }
                if !value.is_object() {
                    return Err(broken());
                }
                return Ok(value);
            }
        }
    }

    pub(super) async fn request(
        &mut self,
        method: &str,
        params: Value,
    ) -> Result<Value, Error> {
        self.request_observing(method, params, |_, _| {}).await
    }

    pub(super) async fn request_observing(
        &mut self,
        method: &str,
        params: Value,
        observe: impl FnMut(&str, &Value),
    ) -> Result<Value, Error> {
        self.exchange(method, params, None, observe)
            .await?
            .ok_or_else(broken)
    }

    /// Only treat the pinned protocol's exact response for this thread as absence.
    pub(super) async fn stored_thread(
        &mut self,
        method: &str,
        params: Value,
    ) -> Result<Option<Value>, Error> {
        if !matches!(method, "thread/resume" | "thread/delete") {
            return Err(broken());
        }
        let thread = params["threadId"].as_str().ok_or_else(broken)?;
        let missing = format!("no rollout found for thread id {thread}");
        let deleted =
            (method == "thread/delete").then(|| format!("thread not found: {thread}"));
        self.exchange(
            method,
            params,
            Some((&missing, deleted.as_deref())),
            |_, _| {},
        )
        .await
    }

    async fn exchange(
        &mut self,
        method: &str,
        params: Value,
        absent: Option<(&str, Option<&str>)>,
        mut observe: impl FnMut(&str, &Value),
    ) -> Result<Option<Value>, Error> {
        let id = self.begin(method, params).await?;
        timeout(LIMIT,async{
            loop {
                let response=self.receive().await?;
                if let Some(server_method)=response.get("method"){
                    if !server_method.is_string(){return Err(broken())}
                    if let Some(server_id)=response.get("id"){
                        self.send(json!({"id":server_id,"error":{"code":-32601,"message":"This operation has no active turn."}})).await?;
                    }else if let Some(method)=server_method.as_str(){
                        observe(method,&response["params"]);
                    }
                } else if response["id"] == id
                    && response["error"]["code"] == -32600
                    && absent.is_some_and(|(missing, deleted)| response["error"]["message"] == missing
                        || deleted.is_some_and(|expected| response["error"]["message"] == expected)) {
                    return Ok(None)
                } else {
                    return self.result(id,response).map(Some)
                }
            }
        }).await.map_err(|_|broken())?
    }

    pub(super) async fn begin(
        &mut self,
        method: &str,
        params: Value,
    ) -> Result<u64, Error> {
        self.sequence = self.sequence.checked_add(1).ok_or_else(broken)?;
        self.authentication_failed = false;
        let mut frame = json!({"id":self.sequence,"method":method});
        if !params.is_null() {
            frame["params"] = params;
        }
        self.send(frame).await?;
        Ok(self.sequence)
    }
    pub(super) fn result(
        &mut self,
        id: u64,
        mut response: Value,
    ) -> Result<Value, Error> {
        if response["id"] != id {
            return Err(broken());
        }
        if let Some(error) = response.get("error") {
            self.authentication_failed = authentication_failure(error);
            return Err(broken());
        }
        response
            .get_mut("result")
            .map(Value::take)
            .ok_or_else(broken)
    }
    /// A provider may send items or tool requests before acknowledging turn/start. They must
    /// pass the exact same thread, turn and lease checks as frames received after the ack.
    pub(super) async fn start_turn(
        &mut self,
        params: Value,
    ) -> Result<(Value, VecDeque<Value>), Error> {
        let mut pending = VecDeque::new();
        let response = self
            .in_turn("turn/start", params, &mut pending)
            .await?
            .ok_or_else(broken)?;
        Ok((response, pending))
    }

    /// Keep interleaved notifications, tool requests and steering acknowledgments in wire order.
    pub(super) async fn in_turn(
        &mut self,
        method: &str,
        params: Value,
        pending: &mut VecDeque<Value>,
    ) -> Result<Option<Value>, Error> {
        let missing = (method == "thread/resume").then(|| {
            format!(
                "no rollout found for thread id {}",
                params["threadId"].as_str().unwrap_or("")
            )
        });
        let id = self.begin(method, params).await?;
        timeout(LIMIT, async {
            let mut bytes = 0;
            for frame in pending.iter() {
                bytes += serde_json::to_vec(frame)?.len();
            }
            loop {
                let frame = self.receive().await?;
                if frame.get("method").is_none() && frame["id"] == id {
                    if frame["error"]["code"] == -32600
                        && missing
                            .as_deref()
                            .is_some_and(|m| frame["error"]["message"] == m)
                    {
                        return Ok(None);
                    }
                    return self.result(id, frame).map(Some);
                }
                // Only responses for an earlier in-flight client request can be deferred.
                if frame.get("method").map_or_else(
                    || frame["id"].as_u64().is_none_or(|other| other >= id),
                    |m| !m.is_string(),
                ) {
                    return Err(broken());
                }
                bytes += serde_json::to_vec(&frame)?.len();
                let limit = if self.image_frames {
                    36 * 1024 * 1024
                } else {
                    FRAME
                };
                if bytes > limit || pending.len() >= 4096 {
                    return Err(broken());
                }
                pending.push_back(frame);
            }
        })
        .await
        .map_err(|_| broken())?
    }

    pub(super) async fn close(mut self) -> Result<(), Error> {
        drop(self.input.take());
        match timeout(Duration::from_secs(5), self.child.wait()).await {
            Ok(Ok(status)) if status.success() => Ok(()),
            _ => {
                let _ = self.child.kill().await;
                let _ = self.child.wait().await;
                Err(broken())
            }
        }
    }
}
