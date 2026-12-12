use super::{
    BROWSER_MAX, Device, Failure, Result, cancelled,
    rpc::{Event, Rpc},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{process::Stdio, sync::Arc, time::Duration};
use tokio::{
    io::AsyncWriteExt,
    sync::watch,
    task::JoinHandle,
    time::{Instant, sleep, timeout},
};
use uuid::Uuid;

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Profiles {
    owner_id: Uuid,
    profile_ids: Vec<Uuid>,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Dispatch {
    Close,
    Idle {
        profiles: Option<Profiles>,
        #[serde(default, deserialize_with = "challenge")]
        verification: Option<Option<Challenge>>,
    },
    Work {
        id: Uuid,
        #[serde(rename = "sessionId")]
        session_id: Uuid,
        body: Call,
        #[serde(default, deserialize_with = "challenge")]
        verification: Option<Option<Challenge>>,
    },
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Challenge {
    epoch: Uuid,
    id: Uuid,
}
fn challenge<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<Challenge>>, D::Error> {
    Option::deserialize(d).map(Some)
}
#[derive(Deserialize)]
struct Call {
    method: String,
    params: Value,
}
fn method(s: &str) -> bool {
    matches!(
        s,
        "initialize"
            | "control"
            | "observe"
            | "navigate"
            | "act"
            | "tabs"
            | "workspace"
            | "preview"
            | "operatorInput"
            | "operatorClipboard"
            | "operatorForeground"
            | "operatorViewport"
            | "operatorEmbed"
            | "operatorContext"
            | "operatorConsole"
            | "operatorDevTools"
            | "clipboard"
            | "fileGesture"
            | "uploadBegin"
            | "uploadPart"
            | "uploadFinish"
            | "downloadBegin"
            | "downloadPart"
            | "downloadFinish"
    )
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Navigation {
    epoch: Uuid,
    command_id: Uuid,
    command: Action,
}
#[derive(Serialize, Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Action {
    Open {
        #[serde(skip_serializing_if = "Option::is_none")]
        url: Option<String>,
    },
    Select {
        tab_id: Uuid,
    },
    Close {
        tab_id: Uuid,
    },
    Navigate {
        tab_id: Uuid,
        url: String,
    },
    Back {
        tab_id: Uuid,
    },
    Forward {
        tab_id: Uuid,
    },
    Reload {
        tab_id: Uuid,
    },
}
#[derive(Deserialize, Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum NavResult {
    Accepted,
    Verify { challenge_id: Uuid },
    Unavailable,
}

async fn navigation(device: &Device, session: Uuid, event: Event) -> Result<Value> {
    if event.method != "operatorNavigation" {
        return Err(Failure::Rejected);
    }
    let cmd: Navigation =
        serde_json::from_value(event.params).map_err(|_| Failure::Rejected)?;
    let address = match &cmd.command {
        Action::Open { url } => url.as_ref(),
        Action::Navigate { url, .. } => Some(url),
        _ => None,
    };
    if address.is_some_and(|s| s.is_empty() || s.chars().count() > 2048) {
        return Err(Failure::Rejected);
    }
    let mut body = json!(cmd);
    body["connectionId"] = json!(device.connection);
    body["accessId"] = json!(session);
    Ok(json!(
        device
            .post::<NavResult>("browser/navigation", &body)
            .await
            .unwrap_or(NavResult::Unavailable)
    ))
}
struct Session {
    id: Uuid,
    worker: Rpc,
    nav: JoinHandle<()>,
    challenge: Option<Uuid>,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.nav.abort();
    }
}
struct Browser {
    device: Arc<Device>,
    session: Option<Session>,
    ready: bool,
    probe: Option<Instant>,
    profiles_at: Instant,
    profiles: Option<Profiles>,
    reply: Option<Value>,
    cleanup_failed: bool,
}

impl Browser {
    async fn close(&mut self) -> Result<()> {
        if self.cleanup_failed {
            return Err(Failure::InvalidReceipt);
        }
        self.reply = None;
        self.profiles_at = Instant::now();
        if let Some(mut session) = self.session.take() {
            session.nav.abort();
            if let Err(error) = session.worker.close().await {
                self.cleanup_failed = true;
                return Err(error);
            }
        }
        Ok(())
    }
    fn start(&mut self, id: Uuid) -> Result<()> {
        self.ready = false;
        self.probe = Some(Instant::now() + Duration::from_secs(15));
        let mut worker = Rpc::start(
            self.device.child("mira-browser.exe", false)?,
            BROWSER_MAX - 1024,
            Duration::from_secs(12),
            true,
        )?;
        let mut events = worker.events()?;
        let responses = worker.responses();
        let device = self.device.clone();
        let nav = tokio::spawn(async move {
            while let Some(event) = events.recv().await {
                if let Some(req) = event.id.clone()
                    && responses
                        .reply(req, navigation(&device, id, event).await)
                        .await
                        .is_err()
                {
                    break;
                }
            }
        });
        self.session = Some(Session {
            id,
            worker,
            nav,
            challenge: None,
        });
        Ok(())
    }
    async fn probe(&mut self) {
        let result = async {
            let output = self
                .device
                .child("mira-browser.exe", false)?
                .arg("--available")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await
                .map_err(|_| Failure::Rejected)?;
            Ok::<_, Failure>(output.success())
        };
        self.ready =
            matches!(timeout(Duration::from_secs(4), result).await, Ok(Ok(true)));
        self.probe = (!self.ready).then(|| Instant::now() + Duration::from_secs(15));
    }
    async fn prune(&mut self, profiles: Profiles) -> Result<()> {
        if profiles.profile_ids.len() > 4 {
            return Err(Failure::InvalidReceipt);
        }
        if self.profiles.as_ref() != Some(&profiles) {
            let mut child = self
                .device
                .child("mira-browser.exe", false)?
                .arg("--prune-profiles")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|_| Failure::InvalidReceipt)?;
            let result = async {
                let mut input = child.stdin.take().ok_or(Failure::InvalidReceipt)?;
                input
                    .write_all(format!("{}\n", json!(&profiles)).as_bytes())
                    .await
                    .map_err(|_| Failure::InvalidReceipt)?;
                drop(input);
                if !child
                    .wait()
                    .await
                    .map_err(|_| Failure::InvalidReceipt)?
                    .success()
                {
                    return Err(Failure::InvalidReceipt);
                }
                Ok(())
            };
            timeout(Duration::from_secs(8), result)
                .await
                .map_err(|_| Failure::InvalidReceipt)??;
            self.profiles = Some(profiles);
        }
        self.profiles_at = Instant::now() + Duration::from_secs(60);
        Ok(())
    }
    async fn step(&mut self) -> Result<()> {
        if self.session.is_none() && self.probe.is_some_and(|t| Instant::now() >= t) {
            self.probe().await;
        }
        let mut body = json!({"protocol":7,"connectionId":self.device.connection,"sessionId":self.session.as_ref().map(|s|s.id),"ready":self.ready});
        if self.session.is_none() && Instant::now() >= self.profiles_at {
            body["checkProfiles"] = json!(true);
        }
        if let Some(reply) = self.reply.as_ref() {
            body["reply"] = reply.clone();
        }
        let started = Instant::now();
        let work = self.device.post::<Dispatch>("browser/poll", &body).await?;
        self.reply = None;
        let verification = match &work {
            Dispatch::Idle { verification, .. } | Dispatch::Work { verification, .. } => {
                verification
            }
            Dispatch::Close => return self.close().await,
        };
        if let (Some(challenge), Some(session)) = (verification, &mut self.session)
            && session.challenge != challenge.as_ref().map(|s| s.id)
        {
            session
                .worker
                .request("verificationChanged", &json!({"challenge":challenge}))
                .await?;
            session.challenge = challenge.as_ref().map(|s| s.id);
        }
        match work {
            Dispatch::Close => unreachable!(),
            Dispatch::Idle { profiles, .. } => {
                if self.session.is_none()
                    && let Some(profiles) = profiles
                {
                    self.prune(profiles).await?;
                }
                tokio::time::sleep_until(started + Duration::from_millis(500)).await;
            }
            Dispatch::Work {
                id,
                session_id,
                body,
                ..
            } => {
                if !self.ready || !method(&body.method) {
                    return Err(Failure::Rejected);
                }
                if self.session.is_none() {
                    if body.method != "initialize" {
                        return Err(Failure::Rejected);
                    }
                    self.start(session_id)?;
                } else if self.session.as_ref().is_some_and(|s| s.id != session_id)
                    || body.method == "initialize"
                {
                    return Err(Failure::Rejected);
                }
                let session = self.session.as_ref().ok_or(Failure::InvalidReceipt)?;
                self.reply = Some(
                    match session.worker.request(&body.method, &body.params).await {
                        Ok(result) => {
                            if body.method == "initialize" {
                                self.ready = true;
                                self.probe = None;
                            }
                            json!({"id":id,"ok":true,"result":result})
                        }
                        Err(Failure::Rejected) => json!({"id":id,"ok":false}),
                        // An interrupted pipe has no confirmed result. End this session
                        // rather than treating it as a refusal from a live renderer.
                        Err(failure) => return Err(failure),
                    },
                );
            }
        }
        Ok(())
    }
}
pub(super) async fn run(
    device: Arc<Device>,
    mut stop: watch::Receiver<bool>,
) -> Result<()> {
    if !device.directory.join("mira-browser.exe").exists() {
        return Ok(());
    }
    let mut state = Browser {
        device,
        session: None,
        ready: false,
        probe: Some(Instant::now()),
        profiles_at: Instant::now(),
        profiles: None,
        reply: None,
        cleanup_failed: false,
    };
    let mut retry = Duration::from_secs(1);
    loop {
        if state
            .session
            .as_ref()
            .is_some_and(|s| *s.worker.stopped().borrow() || s.nav.is_finished())
        {
            state.ready = false;
            state.probe = Some(Instant::now());
            state.close().await?;
        }
        let next = tokio::select! {biased;_=cancelled(&mut stop)=>break,result=state.step()=>result};
        if next.is_err() {
            state.close().await?;
            state.ready = false;
            state.probe = Some(Instant::now());
            tokio::select! {biased;_=cancelled(&mut stop)=>break,_=sleep(retry)=>{}}
            retry = (retry * 2).min(Duration::from_secs(15));
        } else {
            retry = Duration::from_secs(1);
        }
    }
    state.close().await
}
