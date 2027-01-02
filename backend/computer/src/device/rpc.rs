//! Bounded newline JSON RPC to installed child processes. All local authority ends on pipe closure.
use super::{Failure, Result};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, Command},
    sync::{Mutex as AsyncMutex, mpsc, oneshot, watch},
    task::JoinHandle,
    time::timeout,
};

pub(super) struct Event {
    pub id: Option<Value>,
    pub method: String,
    pub params: Value,
}

type Replies = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value>>>>>;
pub(super) struct Rpc {
    child: Child,
    writer: Responder,
    replies: Replies,
    stopped: watch::Receiver<bool>,
    events: Option<mpsc::Receiver<Event>>,
    reader: JoinHandle<()>,
    clean: bool,
}

impl Rpc {
    pub fn start(
        mut command: Command,
        frame: usize,
        wait: Duration,
        clean: bool,
    ) -> Result<Self> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| Failure::InvalidReceipt)?;
        let input = child.stdin.take();
        let stdout = child.stdout.take().ok_or(Failure::InvalidReceipt)?;
        let replies: Replies = Arc::default();
        let (send, events) = mpsc::channel(32);
        let (stop, stopped) = watch::channel(false);
        let pending = replies.clone();
        let pipe = Arc::new(AsyncMutex::new(Pipe {
            input,
            sequence: 0,
            frame,
            stopped: stopped.clone(),
        }));
        let writer = Responder {
            pipe: pipe.clone(),
            timeout: wait,
        };
        let reader = tokio::spawn(async move {
            let mut stream = BufReader::with_capacity(frame.min(64 * 1024), stdout);
            let mut line = Vec::new();
            loop {
                line.clear();
                let read = (&mut stream)
                    .take((frame + 1) as u64)
                    .read_until(b'\n', &mut line)
                    .await;
                if !matches!(read,Ok(n) if n>0 && n<=frame) || line.last() != Some(&b'\n')
                {
                    break;
                }
                let Ok(mut message) = serde_json::from_slice::<Value>(&line) else {
                    break;
                };
                if let Some(method) = message["method"].as_str() {
                    let method = method.to_owned();
                    let id = message.get("id").cloned();
                    if id.as_ref().is_some_and(|v| !v.is_string() && !v.is_i64()) {
                        break;
                    }
                    let params = message
                        .get_mut("params")
                        .map(Value::take)
                        .unwrap_or(Value::Null);
                    if send.try_send(Event { id, method, params }).is_err() {
                        break;
                    }
                } else if let Some(id) = message["id"].as_u64() {
                    let result = if let Some(result) = message.get_mut("result") {
                        Ok(result.take())
                    } else if message["error"]["code"].is_number()
                        && message["error"]["message"].is_string()
                    {
                        Err(Failure::Rejected)
                    } else {
                        break;
                    };
                    if let Some(reply) = pending.lock().unwrap().remove(&id) {
                        let _ = reply.send(result);
                    }
                } else {
                    break;
                }
            }
            let _ = stop.send(true);
            pending.lock().unwrap().clear();
            pipe.lock().await.input.take();
        });
        Ok(Self {
            child,
            writer,
            replies,
            stopped,
            events: Some(events),
            reader,
            clean,
        })
    }
    pub fn stopped(&self) -> watch::Receiver<bool> {
        self.stopped.clone()
    }
    pub fn events(&mut self) -> Result<mpsc::Receiver<Event>> {
        self.events.take().ok_or(Failure::InvalidReceipt)
    }
    pub fn responses(&self) -> Responder {
        self.writer.clone()
    }
    pub async fn request(&self, method: &str, params: &Value) -> Result<Value> {
        timeout(self.writer.timeout, async {
            // The child requires strictly increasing IDs in wire order.
            let mut pipe = self.writer.pipe.lock().await;
            pipe.sequence += 1;
            let id = pipe.sequence;
            let (sender, receiver) = oneshot::channel();
            {
                let mut replies = self.replies.lock().unwrap();
                if replies.len() >= 32 {
                    return Err(Failure::InvalidReceipt);
                }
                replies.insert(id, sender);
            }
            // Drop any abandoned waiter when a grant, peer, or response times out.
            struct Waiter<'a>(&'a Replies, u64);
            impl Drop for Waiter<'_> {
                fn drop(&mut self) {
                    self.0.lock().unwrap().remove(&self.1);
                }
            }
            let _waiter = Waiter(&self.replies, id);
            pipe.send(json!({"id":id,"method":method,"params":params}))
                .await?;
            drop(pipe);
            // A busy WebView may miss a read-only sample. Only abandon the reply
            // after the whole command is on the pipe. Waiter drops this ID, so a
            // late frame cannot answer a later request. Input still fails closed.
            if method == "preview"
                || (method == "workspace" && params.get("input").is_none())
            {
                timeout(Duration::from_secs(2), receiver)
                    .await
                    .map_err(|_| Failure::Rejected)?
                    .map_err(|_| Failure::InvalidReceipt)?
            } else {
                receiver.await.map_err(|_| Failure::InvalidReceipt)?
            }
        })
        .await
        .map_err(|_| Failure::InvalidReceipt)?
    }
    pub async fn close(&mut self) -> Result<()> {
        if let Ok(mut pipe) =
            timeout(Duration::from_secs(1), self.writer.pipe.lock()).await
        {
            pipe.input.take();
        } else {
            self.child
                .start_kill()
                .map_err(|_| Failure::InvalidReceipt)?;
        }
        let exit = timeout(Duration::from_secs(3), self.child.wait()).await;
        let clean = matches!(exit,Ok(Ok(status)) if status.success());
        if !matches!(exit, Ok(Ok(_))) {
            self.child
                .kill()
                .await
                .map_err(|_| Failure::InvalidReceipt)?;
        }
        self.reader.abort();
        if self.clean && !clean {
            return Err(Failure::InvalidReceipt);
        }
        Ok(())
    }
}
impl Drop for Rpc {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

#[derive(Clone)]
pub(super) struct Responder {
    pipe: Arc<AsyncMutex<Pipe>>,
    timeout: Duration,
}
struct Pipe {
    input: Option<ChildStdin>,
    sequence: u64,
    frame: usize,
    stopped: watch::Receiver<bool>,
}
impl Responder {
    pub async fn reply(&self, id: Value, result: Result<Value>) -> Result<()> {
        let msg = match result {
            Ok(value) => json!({"id":id,"result":value}),
            Err(_) => {
                json!({"id":id,"error":{"code":-32601,"message":"Local request unavailable."}})
            }
        };
        timeout(self.timeout, async {
            self.pipe.lock().await.send(msg).await
        })
        .await
        .map_err(|_| Failure::InvalidReceipt)?
    }
}

impl Pipe {
    // Both directions use the same frame budget, including the final newline.
    async fn send(&mut self, message: Value) -> Result<()> {
        let mut bytes =
            serde_json::to_vec(&message).map_err(|_| Failure::InvalidReceipt)?;
        if bytes.len() >= self.frame {
            return Err(Failure::InvalidReceipt);
        }
        bytes.push(b'\n');
        if *self.stopped.borrow() {
            return Err(Failure::InvalidReceipt);
        }
        // A cancelled or failed write must not leave a partial frame reusable.
        let mut input = self.input.take().ok_or(Failure::InvalidReceipt)?;
        input
            .write_all(&bytes)
            .await
            .map_err(|_| Failure::InvalidReceipt)?;
        input.flush().await.map_err(|_| Failure::InvalidReceipt)?;
        self.input = Some(input);
        Ok(())
    }
}
