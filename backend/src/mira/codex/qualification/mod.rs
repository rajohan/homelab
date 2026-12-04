//! Operator-invoked probes. Only synthetic tools are registered in the diagnostic thread.
mod image;
use super::{Connection, Reply, Runtime, report, subscription, threads};
use crate::{Error, mira::executor::leases::Outcome};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};
use uuid::Uuid;

fn failed() -> Error {
    Error::precondition("Codex did not complete the requested runtime qualification.")
}

const ECHO: &str = "mira_qualification_echo";
const WAIT: &str = "mira_qualification_wait";
const IMAGE: &str = "mira_qualification_image";

fn tools(images: bool) -> Value {
    let empty = json!({"type":"object","properties":{},"additionalProperties":false});
    let function = |name: &str, description: &str, schema: Value| {
        json!({
            "type":"function","name":name,"description":description,"inputSchema":schema,"deferLoading":false
        })
    };
    let entries = if images {
        vec![function(
            IMAGE,
            "Return a fresh six-digit synthetic image.",
            empty,
        )]
    } else {
        vec![
            function(
                ECHO,
                "Validate a synthetic marker and return its receipt.",
                json!({
                    "type":"object","properties":{"marker":{"type":"string"}},"required":["marker"],"additionalProperties":false
                }),
            ),
            function(
                WAIT,
                "Wait for the operator probe to interrupt this request.",
                empty,
            ),
        ]
    };
    json!([{"type":"namespace","name":threads::TOOL_NAMESPACE,"description":"Private diagnostic tools.","tools":entries}])
}

struct Step<'a> {
    prompt: &'a str,
    expected: &'a str,
    arguments: Value,
    content: Vec<Value>,
}
struct Observed {
    text: String,
    streamed: bool,
}

async fn turn(
    rpc: &mut Connection,
    workspace: &Path,
    thread: &str,
    step: Step<'_>,
) -> Result<Observed, Error> {
    let (started,mut early)=rpc.start_turn(json!({
        "threadId":thread,"input":[{"type":"text","text":step.prompt,"text_elements":[]}],
        "approvalPolicy":"untrusted","sandboxPolicy":{"type":"readOnly","networkAccess":false},
        "environments":[{"environmentId":"local","cwd":workspace,"runtimeWorkspaceRoots":[workspace]}]
    })).await?;
    let turn = started["turn"]["id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(failed)?;
    let mut called = false;
    let mut streamed = false;
    let mut reply = Reply::default();
    let mut stop_ack = None;
    let mut interrupted = false;
    let observe = async {
        loop {
            let frame = match early.pop_front() {
                Some(f) => f,
                None => rpc.receive().await?,
            };
            let p = &frame["params"];
            if let Some(id) = frame.get("id") {
                if let Some(ack) = stop_ack
                    && frame.get("method").is_none()
                {
                    rpc.result(ack, frame)?;
                    stop_ack = None;
                    if interrupted {
                        break;
                    }
                    continue;
                }
                if frame["method"] != "item/tool/call"
                    || p["threadId"] != thread
                    || p["turnId"] != turn
                    || p["namespace"] != threads::TOOL_NAMESPACE
                    || step.expected.is_empty()
                    || called
                    || p["tool"] != step.expected
                    || p["arguments"] != step.arguments
                {
                    return Err(failed());
                }
                called = true;
                if step.expected == WAIT {
                    let interrupt = rpc
                        .begin("turn/interrupt", json!({"threadId":thread,"turnId":turn}))
                        .await?;
                    stop_ack = Some(interrupt);
                    rpc.send(json!({"id":id,"result":{"success":false,"contentItems":[{"type":"inputText","text":"Interrupted."}]}})).await?;
                } else {
                    rpc.send(json!({"id":id,"result":{"success":true,"contentItems":step.content}})).await?;
                }
                continue;
            }
            let method = frame["method"].as_str().ok_or_else(failed)?;
            if method == "item/agentMessage/delta"
                && p["threadId"] == thread
                && p["turnId"] == turn
                && p["delta"].as_str().is_some_and(|s| !s.is_empty())
            {
                streamed = true;
            }
            if let Some(outcome) =
                report::notification(&mut reply, 0, thread, turn, method, p)?
            {
                match (outcome, step.expected) {
                    (Outcome::Stopped, WAIT) if called => {
                        interrupted = true;
                        if stop_ack.is_none() {
                            break;
                        }
                    }
                    (Outcome::Completed, expected)
                        if expected != WAIT && (called || expected.is_empty()) =>
                    {
                        break;
                    }
                    _ => return Err(failed()),
                }
            }
        }
        Ok(Observed {
            text: reply.published_text(),
            streamed,
        })
    };
    tokio::time::timeout(Duration::from_secs(90), observe)
        .await
        .map_err(|_| failed())?
}

fn simple(prompt: &str) -> Step<'_> {
    Step {
        prompt,
        expected: "",
        arguments: Value::Null,
        content: vec![],
    }
}

async fn resume(
    runtime: &Runtime,
    params: &Value,
    id: &str,
) -> Result<Connection, Error> {
    let mut rpc = runtime.connect().await?;
    let mut params = params.clone();
    params["threadId"] = json!(id);
    params["excludeTurns"] = json!(true);
    let r = rpc.request("thread/resume", params).await?;
    if threads::validate(&r, &runtime.config.workspace, false)? != id {
        return Err(failed());
    }
    Ok(rpc)
}

async fn lifecycle(
    runtime: &Runtime,
    mut rpc: Connection,
    params: &Value,
    id: &str,
) -> Result<(), Error> {
    let workspace = &runtime.config.workspace;
    let marker = Uuid::now_v7().to_string();
    let receipt = Uuid::now_v7().to_string();
    let prompt = format!(
        "Call {ECHO} once with marker {marker}. Reply with exactly the receipt returned by the tool. Remember it."
    );
    let first = turn(
        &mut rpc,
        workspace,
        id,
        Step {
            prompt: &prompt,
            expected: ECHO,
            arguments: json!({"marker":marker}),
            content: vec![json!({"type":"inputText","text":receipt})],
        },
    )
    .await?;
    if !first.streamed || first.text.trim() != receipt {
        return Err(failed());
    }
    rpc.close().await?;
    let mut rpc = resume(runtime, params, id).await?;
    let recalled = turn(
        &mut rpc,
        workspace,
        id,
        simple("Repeat exactly the previous receipt without using tools."),
    )
    .await?;
    if recalled.text.trim() != receipt {
        return Err(failed());
    }
    turn(
        &mut rpc,
        workspace,
        id,
        Step {
            prompt: "Call mira_qualification_wait exactly once now.",
            expected: WAIT,
            arguments: json!({}),
            content: vec![],
        },
    )
    .await?;
    rpc.close().await?;
    let mut rpc = resume(runtime, params, id).await?;
    let recovered = turn(
        &mut rpc,
        workspace,
        id,
        simple("Reply with exactly MIRA_READY without using tools."),
    )
    .await?;
    rpc.close().await?;
    if recovered.text.trim() != "MIRA_READY" {
        return Err(failed());
    }
    Ok(())
}

async fn vision(runtime: &Runtime, mut rpc: Connection, id: &str) -> Result<(), Error> {
    let mut previous = String::new();
    for _ in 0..2 {
        let (answer, content) = loop {
            let pair = image::challenge()?;
            if pair.0 != previous {
                break pair;
            }
        };
        let checked=turn(&mut rpc,&runtime.config.workspace,id,Step {
            prompt:"Call mira_qualification_image once. Display the returned input image using the code-mode image helper, read the six digits from the new image and reply with just those digits.",
            expected:IMAGE, arguments:json!({}),content,
        }).await?;
        if checked.text.trim() != answer {
            return Err(failed());
        }
        previous = answer;
    }
    rpc.close().await
}

pub(crate) async fn qualify(path: &Path, images: bool) -> Result<Value, Error> {
    let runtime = Runtime::load(path).await?;
    let mut rpc = runtime.connect().await?;
    if !subscription::account(&mut rpc, false).await?.0 {
        return Err(Error::precondition(
            "Sign in with the isolated qualification profile first.",
        ));
    }
    let catalog = subscription::models(&mut rpc).await?;
    let model = catalog
        .iter()
        .find(|m| {
            runtime
                .configured_model()
                .map_or(m["isDefault"] == true, |id| m["model"] == id)
        })
        .filter(|m| {
            !images
                || m["inputModalities"]
                    .as_array()
                    .is_some_and(|modes| modes.iter().any(|s| s == "image"))
        })
        .and_then(|m| m["model"].as_str())
        .ok_or_else(failed)?;
    let params = json!({"model":model,"cwd":runtime.config.workspace,"sandbox":"read-only","approvalPolicy":"untrusted",
        "developerInstructions":"You are testing the Homelab runtime. Use only the supplied synthetic tools. Follow the requested output format.",
        "config":{"web_search":"disabled"}});
    let mut start = params.clone();
    start["ephemeral"] = json!(images);
    start["allowProviderModelFallback"] = json!(false);
    start["dynamicTools"] = tools(images);
    let r = rpc.request("thread/start", start).await?;
    let thread = threads::validate(&r, &runtime.config.workspace, images)?;
    if images {
        vision(&runtime, rpc, &thread).await?;
        return Ok(json!({"model":model,"imageToolOutput":true,"freshImages":2}));
    }
    let result = lifecycle(&runtime, rpc, &params, &thread).await;
    let mut cleanup = runtime.connect().await?;
    cleanup
        .stored_thread("thread/delete", json!({"threadId":thread}))
        .await?;
    cleanup.close().await?;
    result?;
    Ok(
        json!({"model":model,"streaming":true,"tools":true,"processResume":true,"interruption":true,"recovery":true}),
    )
}
