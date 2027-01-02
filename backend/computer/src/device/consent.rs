use super::{
    Device, Failure, Result,
    actions::{Input, Operation},
    cancelled,
    host::{self, Driver, Reply},
    rpc::Rpc,
};
#[path = "../../../windows/src/consent/deadlines.rs"]
mod deadlines;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::HashSet, sync::Arc, time::Duration};
use tokio::{
    sync::watch,
    time::{Instant, sleep, timeout, timeout_at},
};
use uuid::Uuid;

#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    id: Uuid,
    computer_id: Uuid,
    run_id: Uuid,
    mode: String,
    state: String,
    expires_at: String,
    #[serde(default = "window")]
    scope: String,
    #[serde(default)]
    keep_open: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    automatic: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    consent_expires_at: Option<String>,
}
fn window() -> String {
    "window".to_owned()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pending {
    request: Option<Request>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Claimed {
    command: Option<Command>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Command {
    access_id: Uuid,
    connection_id: Uuid,
    target_id: Uuid,
    command_id: Uuid,
    valid_for_ms: u64,
    operation: Operation,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Permit {
    id: Uuid,
    connection_id: Uuid,
    target_id: Uuid,
    mode: String,
    valid_for_ms: u64,
}
struct Grant<'a> {
    device: &'a Device,
    request: &'a Request,
    target: Uuid,
    deadline: Instant,
}
impl Grant<'_> {
    fn binding(&self) -> Value {
        json!({"accessId":self.request.id,"connectionId":self.device.connection,"targetId":self.target})
    }
    async fn check(&self, surface: &Rpc) -> Result<Instant> {
        if self.request.automatic && !self.device.chat_control() {
            return Err(Failure::Rejected);
        }
        let started = Instant::now();
        let expiry = self.deadline.min(started + Duration::from_secs(5));
        let checked = async {
            let binding = json!({
                "id": self.request.id, "connectionId": self.device.connection,
                "targetId": self.target, "mode": self.request.mode
            });
            let permit: Permit = self.device.post("access/permit", &binding).await?;
            if permit.id != self.request.id
                || permit.connection_id != self.device.connection
                || permit.target_id != self.target
                || permit.mode != self.request.mode
                || !(1..=5000).contains(&permit.valid_for_ms)
            {
                return Err(Failure::InvalidReceipt);
            }
            let until = expiry.min(started + Duration::from_millis(permit.valid_for_ms));
            timeout_at(until, host::ready(surface))
                .await
                .map_err(|_| Failure::Rejected)??;
            if Instant::now() >= until {
                return Err(Failure::Rejected);
            }
            Ok(until)
        };
        timeout_at(expiry, checked)
            .await
            .map_err(|_| Failure::Rejected)?
    }
    async fn monitor(&self, surface: &Rpc, mut until: Instant) -> Result<()> {
        loop {
            let delay = until.saturating_duration_since(Instant::now()) / 2;
            sleep(delay.min(Duration::from_secs(1))).await;
            until = timeout_at(until, self.check(surface))
                .await
                .map_err(|_| Failure::Rejected)??;
        }
    }
    async fn commands(
        &self,
        surface: &Rpc,
        driver: &mut Driver,
        mut selection: Value,
    ) -> Result<()> {
        // A window list doesn't need a display worker. Start only the worker
        // selected by the first actual observation in direct chat.
        if self.request.automatic {
            // Starting chat grants a choice of targets, never an implicit desktop read.
            selection = Value::Null;
        } else {
            driver.open(self.device, &selection).await?;
        }
        self.check(surface).await?;
        let mut seen = HashSet::new();
        loop {
            let started = Instant::now();
            let Claimed { command } =
                self.device.post("commands/claim", &self.binding()).await?;
            let Some(command) = command else {
                // The receiver already waited for work. Pace older receivers and
                // failed listeners without delaying a delivered command.
                tokio::time::sleep_until(started + Duration::from_millis(500)).await;
                continue;
            };
            if command.access_id != self.request.id
                || command.connection_id != self.device.connection
                || command.target_id != self.target
                || !(1..=10_000).contains(&command.valid_for_ms)
                || seen.len() >= 16_384
                || !seen.insert(command.command_id)
            {
                return Err(Failure::Rejected);
            }
            let until = started + Duration::from_millis(command.valid_for_ms);
            if Instant::now() >= until {
                return Err(Failure::Rejected);
            }
            let mut dispatched = false;
            let mut close_worker = false;
            let operation = async {
                let permit = self.check(surface).await?;
                let observe = matches!(command.operation, Operation::Observe(_));
                if !command.operation.permitted(
                    &self.request.mode,
                    &self.request.scope,
                    self.request.automatic,
                ) {
                    return Err(Failure::Rejected);
                }
                let Reply {
                    mut result,
                    read_at,
                } = if let Operation::Observe(options) = &command.operation
                    && let Some(reply) = driver
                        .select_target(surface, &mut selection, options.target)
                        .await?
                {
                    Reply::single(if options.changes_since.is_some() {
                        json!({"comparison":"expired"})
                    } else {
                        reply
                    })
                } else if matches!(
                    command.operation,
                    Operation::Input(Input::Sequence { .. })
                ) && (permit.saturating_duration_since(Instant::now())
                    < Duration::from_secs(3)
                    || until.saturating_duration_since(Instant::now())
                        < Duration::from_secs(5))
                {
                    // The claim clock includes long polling. Leave room for
                    // a full hold, release and acknowledgement on the PC.
                    Reply::single(json!({"effect":"refused","sentSteps":0}))
                } else {
                    if observe && driver.rotate_due() {
                        driver.close_worker().await?;
                        self.check(surface).await?;
                        driver.open(self.device, &selection).await?;
                        self.check(surface).await?;
                    }
                    dispatched = !observe;
                    driver
                        .perform(&command.operation, surface, &selection)
                        .await?
                };
                // A revoked permit after a known native outcome ends this
                // grant just like monitor(). Keep transport and receipt
                // failures strict. Never resend an unacknowledged action.
                let unknown = result["effect"] == "unknown";
                dispatched = unknown;
                self.check(surface).await?;
                let mut read_error = None;
                // Inspect on the PC, without another model turn. Never repeat an
                // action on an uncertain result. Guide marks do not send input.
                if let Some(read_at) = read_at
                    && !driver.rotate_due()
                    && until.saturating_duration_since(Instant::now())
                        >= Duration::from_secs(2)
                {
                    // Count pointer feedback and the permit round trip
                    // towards the time allowed for a repaint.
                    if read_at > Instant::now() {
                        tokio::time::sleep_until(read_at).await;
                    }
                    // Keep time for the known input receipt even if the
                    // optional read stalls. Never reuse a timed-out worker.
                    let after = timeout_at(
                        until - Duration::from_secs(1),
                        driver.observe(
                            &selection,
                            host::Read::AfterInput {
                                confirmed: result["effect"] == "confirmed",
                            },
                        ),
                    )
                    .await;
                    self.check(surface).await?;
                    match after {
                        Ok(Ok(frame)) if frame.get("unavailable").is_none() => {
                            result["observation"] = frame;
                        }
                        Ok(Ok(_)) => {}
                        Ok(Err(error)) => read_error = Some(error),
                        Err(_) => close_worker = true,
                    }
                }
                dispatched = !observe;
                let mut receipt = self.binding();
                receipt["commandId"] = json!(command.command_id);
                receipt["result"] = result;
                let ack = self
                    .device
                    .post::<Value>("commands/finish", &receipt)
                    .await?;
                // The server closes the grant for unknown results and expired
                // commands. An exact negative reply is a valid acknowledgement.
                let retired =
                    ack == json!({"commandId":command.command_id,"accepted":false});
                if !retired
                    && (unknown
                        || ack != json!({"commandId":command.command_id,"accepted":true}))
                {
                    return Err(Failure::InvalidReceipt);
                }
                if let Some(error) = read_error {
                    // A bad worker reply still ends access, even when the
                    // preceding input receipt reached the server.
                    dispatched = false;
                    return Err(error);
                }
                Ok(retired)
            };
            match timeout_at(until, operation).await {
                // A further read needs a new worker and all permit checks.
                // Failed native cleanup remains fatal for this connection.
                Ok(Ok(false)) if close_worker => driver.close().await?,
                Ok(Ok(false)) => {}
                Ok(Ok(true)) => return Ok(()),
                // A broken transport retires this generation. Presence can
                // reconnect after cleanup, but must never replay a delivery.
                Err(_) => return Err(Failure::Unavailable),
                Ok(Err(Failure::Rejected)) if dispatched => {
                    return Err(Failure::Unavailable);
                }
                Ok(Err(error)) => return Err(error),
            }
        }
    }
}
async fn review(
    device: &Device,
    request: &Request,
    stop: &mut watch::Receiver<bool>,
) -> Result<()> {
    let Ok(times) = deadlines::verify(
        request
            .consent_expires_at
            .as_deref()
            .ok_or(Failure::Rejected)?,
        &request.expires_at,
        request.keep_open,
        request.automatic,
    ) else {
        // Nothing has been opened or dispatched. Retire just this invitation
        // through the normal stop path and keep the paired worker connected.
        return Ok(());
    };
    let deadline = Instant::from_std(times.session);
    let mut surface = host::visible(device)?;
    let mut events = surface.events()?;
    let mut stopped = surface.stopped();
    let mut driver = Driver::new();
    let consent = async {
        // An unanswered invitation ends like a decline. The paired device stays online.
        let selection = timeout_at(
            Instant::from_std(times.selection),
            host::select(
                &surface,
                &mut events,
                json!(request),
                device.origin.as_str(),
            ),
        )
        .await
        .unwrap_or(Ok(None))?;
        let Some(selection) = selection else {
            return Ok(());
        };
        let grant = Grant {
            device,
            request,
            target: Uuid::new_v4(),
            deadline,
        };
        let active = async {
            let binding = json!({"id":request.id,"connectionId":device.connection,"targetId":grant.target});
            let receipt: Request = device.post("access/accept", &binding).await?;
            let mut expected = request.clone();
            expected.state = "active".into();
            expected.consent_expires_at = None;
            if receipt != expected {
                return Err(Failure::Rejected);
            }
            let until = grant.check(&surface).await?;
            tokio::select! {
                biased;
                result = grant.monitor(&surface,until) => match result {
                    Err(Failure::Rejected) => Ok(()),
                    other => other,
                },
                result = grant.commands(&surface,&mut driver,selection) => result,
            }
        };
        tokio::select! {
            biased;
            event = events.recv() => match event {
                Some(event) if event.id.is_none() && event.method == "consent/stopped" && event.params == json!({}) => Ok(()),
                _ => Err(Failure::InvalidReceipt),
            },
            // A run may end while a permit check is pending. A refusal ends
            // this grant. Malformed replies still stop the connection.
            result = timeout_at(deadline, active) => match result {
                Ok(Err(Failure::Rejected)) | Err(_) => Ok(()),
                Ok(outcome) => outcome,
            },
        }
    };
    let result = tokio::select! {
        biased;
        _ = cancelled(stop) => Ok(()),
        _ = cancelled(&mut stopped) => Ok(()),
        result = consent => result,
    };
    let (driver, surface) = tokio::join!(driver.close(), surface.close());
    driver.and(surface).and(result)
}
pub(super) async fn run(
    device: Arc<Device>,
    mut stop: watch::Receiver<bool>,
) -> Result<()> {
    let mut seen = HashSet::new();
    loop {
        let started = Instant::now();
        let generation =
            json!({"connectionId":device.connection,"chatControl":device.chat_control()});
        let pending = tokio::select! {
            biased;
            _ = cancelled(&mut stop) => return Ok(()),
            result = device.post::<Pending>("access/pending", &generation) => result,
        };
        // An unavailable read with no local consent grant can wait for the next
        // poll. The shared presence lease still supervises the device worker.
        let request = match pending {
            Ok(pending) => pending.request,
            Err(Failure::Unavailable) => None,
            // No access grant is active. Let presence recheck pairing if this
            // generation expired while Windows was asleep.
            Err(Failure::Rejected) => return Err(Failure::Unavailable),
            Err(failure) => return Err(failure),
        };
        if let Some(request) = request {
            if request.computer_id != device.id
                || request.state != "pending"
                || (request.automatic
                    && (request.keep_open
                        || request.mode != "control"
                        || request.scope != "displays"))
                || !matches!(request.mode.as_str(), "view" | "control")
                || !matches!(request.scope.as_str(), "window" | "desktop" | "displays")
            {
                return Err(Failure::Rejected);
            }
            if !seen.contains(&request.id) {
                if seen.len() >= 16_384 {
                    return Err(Failure::Rejected);
                }
                seen.insert(request.id);
                let reviewed = if request.automatic && !device.chat_control() {
                    Ok(())
                } else {
                    review(&device, &request, &mut stop).await
                };
                // Consent is always retired locally first. A missing remote acknowledgement
                // cannot reopen a target or repeat a command.
                let _ = timeout(
                    Duration::from_secs(2),
                    device.post::<Value>("access/stop", &json!({"id":request.id})),
                )
                .await;
                reviewed?;
            }
        }
        tokio::select! {
            biased;
            _ = cancelled(&mut stop) => return Ok(()),
            _ = tokio::time::sleep_until(started + Duration::from_secs(2)) => {},
        }
    }
}
