use super::{
    Event, Events,
    process::{self, Notice, Operation, Output},
    update::{Artifact, OfferResult, Status},
};
use crate::installation;
use serde_json::{Value, json};
use std::{fs::File, io, sync::mpsc::Sender, thread};
use uuid::Uuid;

pub(super) struct Dialog {
    pub session: u64,
    pub revision: u64,
    pub model: Option<Value>,
}
impl Dialog {
    pub fn show(&mut self, kind: &str, title: &str, detail: &str) {
        if self.model.is_none() {
            self.session += 1;
        }
        self.revision += 1;
        self.model = Some(
            json!({"session":self.session,"revision":self.revision,"kind":kind,"title":title,"detail":detail}),
        );
    }
    pub fn dismiss(&mut self) {
        self.model = None;
        self.revision += 1;
    }
    fn progress(&mut self, message: &str, percent: Option<u8>) {
        self.show("progress", message, "");
        if let (Some(model), Some(value)) = (&mut self.model, percent) {
            model["percent"] = json!(value);
            // The native recovery surface displays text if WebView2 is missing.
            model["detail"] = json!(format!("{value}%"));
        }
    }
}
struct Running {
    seq: u64,
    op: Operation,
    stop: Sender<()>,
}
pub(super) struct State {
    pub message: String,
    pub computer: Option<Uuid>,
    pub available: Option<String>,
    pub dialog: Dialog,
    pub setup: super::setup::Status,
    pub inspection: super::setup::Inspection,
    seq: u64,
    connection: Option<Running>,
    discovery: Option<Running>,
    include_prereleases: bool,
    download: Option<Running>,
    update_message: Option<String>,
    update_percent: Option<u8>,
    verified: Option<Artifact>,
    install_after_stop: bool,
    installing: Option<u32>,
    reconnect: bool,
    resume_on_unlock: bool,
    stopping: bool,
    blocked: bool,
    closing: bool,
    lease: Option<File>,
    pub installed: Option<String>,
    events: Events,
}
impl State {
    pub fn new(lease: File, events: Events) -> Self {
        Self {
            message: "Disconnected".into(),
            computer: None,
            available: None,
            setup: super::setup::Status::Idle,
            inspection: super::setup::Inspection::default(),
            dialog: Dialog {
                session: 0,
                revision: 0,
                model: None,
            },
            seq: 0,
            connection: None,
            discovery: None,
            include_prereleases: super::installation::prereleases(None).unwrap_or(false),
            download: None,
            update_message: None,
            update_percent: None,
            verified: None,
            install_after_stop: false,
            installing: None,
            reconnect: false,
            resume_on_unlock: false,
            stopping: false,
            blocked: false,
            closing: false,
            lease: Some(lease),
            installed: None,
            events,
        }
    }
    pub fn busy(&self) -> bool {
        self.connection.is_some()
            || self.resume_on_unlock
            || self.update_message.is_some()
            || self.download.is_some()
            || self.installing.is_some()
    }
    pub fn can_start(&self) -> bool {
        !self.setup.running()
            && !self.busy()
            && !self.stopping
            && !self.blocked
            && !self.closing
    }
    pub fn can_stop(&self) -> bool {
        self.busy() && !self.stopping && self.installing.is_none()
    }
    pub fn can_exit(&self) -> bool {
        self.installing.is_none() && !self.closing && !self.setup.running()
    }
    pub fn can_update(&self) -> bool {
        !self.setup.running()
            && !self.blocked
            && !self.stopping
            && !self.closing
            && self.update_message.is_none()
            && self.download.is_none()
            && self.installing.is_none()
            && self
                .connection
                .as_ref()
                .is_none_or(|c| c.op == Operation::Run)
    }
    pub fn can_setup(&self) -> bool {
        self.can_update() && self.dialog.model.is_none()
    }
    pub fn setup_computer(&self) -> Option<Uuid> {
        self.computer.filter(|_| {
            self.can_stop()
                && self
                    .connection
                    .as_ref()
                    .is_some_and(|c| c.op == Operation::Run)
        })
    }
    pub fn can_open_update(&self) -> bool {
        self.can_update() || (self.update_message.is_some() && !self.closing)
    }
    pub fn current_message(&self) -> &str {
        self.update_message.as_deref().unwrap_or(&self.message)
    }
    pub fn updating(&self) -> bool {
        self.update_message.is_some()
    }
    pub fn connection_action(&self) -> &'static str {
        if self.updating() {
            return if self.connection.is_some() || self.resume_on_unlock {
                "Cancel update and disconnect"
            } else {
                "Cancel update"
            };
        }
        match self.connection.as_ref().map(|run| run.op) {
            Some(Operation::Pair(_)) => "Stop pairing",
            Some(Operation::Forget) => "Stop unpairing",
            _ if self.busy() => "Stop connection",
            _ => "Connect",
        }
    }
    pub fn reopen_connected(&self) -> bool {
        self.reconnect
    }
    pub fn snapshot(&self) -> homelab_browser::wire::desktop::State {
        homelab_browser::wire::desktop::State {
            message: self.current_message().to_owned(),
            computer_id: self.computer,
            chat_control: self.computer.map(crate::installation::chat_computer),
            busy: self.busy(),
            can_start: self.can_start(),
            can_stop: self.can_stop(),
            can_update: self.can_open_update(),
            update_percent: self.update_percent,
            setup: Some(self.setup.snapshot(self.can_setup())),
            setup_check: Some(self.inspection.snapshot(self.setup_computer())),
            start_on_login: None,
            include_prereleases: Some(self.include_prereleases),
            can_change_prereleases: Some(
                self.can_update() && self.dialog.model.is_none(),
            ),
            native_browser: None,
            browser_attached: None,
        }
    }
    fn spawn(&mut self, op: Operation, ticket: Option<String>) -> Running {
        self.seq += 1;
        let seq = self.seq;
        let events = self.events.clone();
        Running {
            seq,
            op,
            stop: process::start(op, ticket, move |notice| {
                events.push(Event::Process(seq, op, notice))
            }),
        }
    }
    pub fn connect(
        &mut self,
        op: Operation,
        ticket: Option<String>,
    ) -> Result<(), &'static str> {
        if !self.can_start() {
            return Err("Finish or stop the current computer operation first.");
        }
        if matches!(op, Operation::Pair(_)) && self.computer.is_some() {
            return Err(
                "Remove the existing local pairing before pairing this PC again.",
            );
        }
        self.message = match op {
            Operation::Run => "Connecting…",
            Operation::Pair(_) => "Pairing…",
            Operation::Forget => "Removing pairing…",
            _ => return Err("Unknown connection operation."),
        }
        .into();
        self.connection = Some(self.spawn(op, ticket));
        Ok(())
    }
    pub fn stop(&mut self) {
        if self.resume_on_unlock {
            self.resume_on_unlock = false;
            if self.connection.is_none() {
                self.message = "Disconnected".into();
            }
        }
        if !self.can_stop() {
            return;
        }
        self.reconnect = false;
        self.install_after_stop = false;
        self.stopping = true;
        if let Some(c) = &self.connection {
            let _ = c.stop.send(());
        }
        if let Some(d) = &self.download {
            let _ = d.stop.send(());
        }
        self.verified.take();
        self.dialog.dismiss();
        self.update_message = None;
        self.update_percent = None;
        self.message = "Stopping…".into();
        if self.connection.is_none() && self.download.is_none() {
            self.stopping = false;
            self.message = "Disconnected".into();
        }
    }
    pub fn session_unavailable(&mut self) {
        // Accepting an update already asked the connection to stop. Its completion
        // must still install the verified artifact and honor the chosen reconnect.
        if self.install_after_stop {
            return;
        }
        let resume = self.resume_on_unlock
            || (!self.stopping
                && !self.closing
                && self
                    .connection
                    .as_ref()
                    .is_some_and(|run| run.op == Operation::Run));
        self.stop();
        self.resume_on_unlock = resume;
    }
    pub fn resume_session(&mut self) -> bool {
        if !self.resume_on_unlock || self.blocked || self.closing {
            self.resume_on_unlock = false;
            return false;
        }
        self.resume_on_unlock = false;
        if self.can_start() && crate::browser::ready_desktop().is_ok() {
            let _ = self.connect(Operation::Run, None);
            return false;
        }
        self.resume_on_unlock = true;
        true
    }
    pub fn close(&mut self) {
        if !self.can_exit() {
            return;
        }
        self.closing = true;
        if let Some(d) = &self.discovery {
            let _ = d.stop.send(());
        }
        self.stop();
    }
    pub fn done(&self) -> bool {
        self.closing
            && self.connection.is_none()
            && self.download.is_none()
            && self.discovery.is_none()
            && self.installing.is_none()
    }
    pub fn set_prereleases(&mut self, enabled: bool) -> Result<(), &'static str> {
        if !self.can_update() {
            return Err("Finish or stop the current computer operation first.");
        }
        self.include_prereleases = super::installation::prereleases(Some(enabled))
            .map_err(|_| "Could not save the Windows update preference.")?;
        self.available = None;
        self.check();
        Ok(())
    }
    pub fn check(&mut self) {
        if self.can_update() && self.discovery.is_none() {
            self.discovery =
                Some(self.spawn(Operation::Discover(self.include_prereleases), None));
        }
    }
    fn start_download(&mut self) {
        self.download =
            Some(self.spawn(Operation::Download(self.include_prereleases), None));
    }
    pub fn update(&mut self) {
        if self.dialog.model.is_some() {
            return;
        }
        if let Some(msg) = &self.update_message {
            self.dialog.progress(msg, self.update_percent);
            return;
        }
        if !self.can_update() {
            return;
        }
        self.reconnect = false;
        self.progress("Checking for updates…".into(), None, true);
        if let Some(d) = &self.discovery {
            let _ = d.stop.send(());
        } else {
            self.start_download();
        }
    }
    fn progress(&mut self, s: String, percent: Option<u8>, open: bool) {
        if open || self.dialog.model.is_some() {
            self.dialog.progress(&s, percent);
        }
        self.update_message = Some(s);
        self.update_percent = percent;
    }
    fn end(&mut self, notice: Option<(&str, &str)>) {
        self.update_message = None;
        self.update_percent = None;
        self.install_after_stop = false;
        self.verified.take();
        if let Some((title, detail)) = notice
            && self.dialog.model.is_some()
            && !self.closing
            && !self.stopping
        {
            self.dialog.show("notice", title, detail);
        } else {
            self.dialog.dismiss();
        }
        if self.connection.is_none() {
            self.stopping = false;
        }
        if self.reconnect && self.can_start() {
            self.reconnect = false;
            let _ = self.connect(Operation::Run, None);
        }
    }
    fn offer(&mut self, a: Artifact) {
        self.available = Some(a.version.clone());
        let detail = if self.connection.is_some() {
            "Current PC access will end. Homelab will reopen and reconnect this PC. Screen control will require fresh approval."
        } else {
            "Homelab will reopen with this PC disconnected."
        };
        self.dialog.show(
            "offer",
            &format!("Update to Homelab {}?", a.version),
            detail,
        );
        self.update_message = Some(format!("Homelab {} is ready to install.", a.version));
        self.update_percent = None;
        self.verified = Some(a);
    }
    pub fn decision(&mut self, action: &str) {
        if self.dialog.model.is_none() {
            return;
        }
        if action == format!("dismiss:{}", self.dialog.session) {
            self.dialog.dismiss();
            if self.verified.is_some() && !self.install_after_stop {
                self.end(None);
            }
        } else if action == format!("accept:{}", self.dialog.revision)
            && self.verified.is_some()
            && !self.install_after_stop
            && self.installing.is_none()
        {
            if let Some(c) = &self.connection {
                self.install_after_stop = true;
                self.reconnect = true;
                let _ = c.stop.send(());
                self.progress(
                    "Ending local computer access before updating…".into(),
                    None,
                    true,
                );
            } else {
                self.install();
            }
        }
    }
    fn install(&mut self) {
        self.install_after_stop = false;
        let Some(a) = self.verified.take() else {
            return;
        };
        if self.blocked || self.stopping || self.closing || a.require_fresh().is_err() {
            self.end(Some((
                "Homelab couldn’t update",
                "The verified update is no longer available. Check for updates again.",
            )));
            return;
        }
        let id = (Uuid::new_v4().as_u128() as u32 & i32::MAX as u32).max(1);
        self.installing = Some(id);
        let version = a.version.clone();
        self.progress(format!("Installing Homelab {version}…"), None, true);
        self.lease.take();
        let events = self.events.clone();
        thread::spawn(move || events.push(Event::Installed(version, a.install(id))));
    }
    // Installer messages are for display only. Only the supervised job can
    // confirm the result, release the lease or start the new app.
    pub fn install_progress(&mut self, id: u32, percent: u8) {
        if id == 0
            || self.installing != Some(id)
            || self.update_percent.is_some_and(|old| old >= percent)
        {
            return;
        }
        if percent == 101 {
            // Ignore late gauge messages during Setup's final checks.
            self.installing = Some(0);
            self.progress("Finishing installation…".into(), None, false);
        } else if let Some(version) = &self.available {
            self.progress(
                format!("Installing Homelab {version}…"),
                Some(percent),
                false,
            );
        }
    }
    pub fn installed(&mut self, version: String, result: io::Result<bool>) {
        self.installing = None;
        self.update_percent = None;
        match result {
            Ok(true) => {
                self.installed = Some(version);
                self.closing = true;
                self.end(None);
            }
            Ok(false) => {
                self.lease = installation::open().ok();
                self.blocked |= self.lease.is_none();
                self.end(Some((
                    "Homelab couldn’t update",
                    "Setup did not complete. Close other Homelab clients and try again.",
                )));
            }
            Err(_) => {
                self.blocked = true;
                self.end(Some((
                    "Homelab couldn’t update",
                    "Setup could not be confirmed. Let setup finish, then reopen Homelab from Start.",
                )));
            }
        }
    }
    pub fn process(&mut self, seq: u64, op: Operation, notice: Notice) {
        let slot = match op {
            Operation::Discover(_) => &mut self.discovery,
            Operation::Download(_) => &mut self.download,
            _ => &mut self.connection,
        };
        if !slot.as_ref().is_some_and(|p| p.seq == seq) {
            return;
        }
        let (clean, result) = match notice {
            Notice::Finished { clean, result } => {
                slot.take();
                (clean, result)
            }
            Notice::Connected => {
                if !self.stopping && !self.blocked {
                    self.message = "Connected".into();
                }
                return;
            }
            Notice::Reconnecting => {
                if !self.stopping && !self.blocked {
                    self.message = "Reconnecting".into();
                }
                return;
            }
            Notice::Paired(id) => {
                self.computer = Some(id);
                return;
            }
            Notice::Unpaired => {
                self.computer = None;
                return;
            }
            Notice::Downloading(version, percent) => {
                if !self.closing && !self.stopping {
                    self.available = Some(version.clone());
                    if percent == 100 {
                        self.progress(
                            format!("Verifying Homelab {version}…"),
                            None,
                            false,
                        );
                    } else {
                        self.progress(
                            format!("Downloading Homelab {version}…"),
                            Some(percent),
                            false,
                        );
                    }
                }
                return;
            }
        };
        let stopped = self.stopping;
        if self.connection.is_none() && self.download.is_none() {
            self.stopping = false;
            if stopped {
                self.message = "Disconnected".into();
            }
        }
        self.blocked |= !clean;
        if self.blocked {
            self.message =
                "Process cleanup could not be confirmed. Close Homelab before reconnecting.".into();
        }
        match op {
            Operation::Discover(previews) => {
                if self.update_message.is_some() && self.download.is_none() {
                    if !self.blocked && !self.stopping && !self.closing {
                        self.start_download();
                    } else {
                        self.end(None);
                    }
                } else if previews != self.include_prereleases {
                    // Ignore a background result from the previous channel.
                    self.check();
                } else {
                    self.available = match result {
                        Some(Output::Release(OfferResult::Available(v))) => Some(v),
                        _ => None,
                    };
                }
            }
            Operation::Download(_) => {
                if stopped || self.closing {
                    self.end(None);
                    return;
                }
                if self.blocked {
                    self.end(Some((
                        "Reopen Homelab to check for updates",
                        "Windows could not confirm that the previous process stopped. Exit Homelab and open it again.",
                    )));
                    return;
                }
                self.available = None;
                match result {
                    Some(Output::Release(OfferResult::Download(a))) => self.offer(a),
                    Some(Output::Release(OfferResult::State(s, v))) => {
                        let version = v.as_deref().unwrap_or("");
                        let (title, detail) = match s {
                            Status::Current => (
                                "Homelab is up to date".into(),
                                if self.include_prereleases {
                                    "There’s no newer Windows release or pre-release to install."
                                } else {
                                    "There’s no newer stable Windows release to install."
                                },
                            ),
                            Status::Publishing => (
                                format!("Homelab {version} is being published"),
                                "The Windows installer will be available after the release build is verified. Homelab will check again automatically.",
                            ),
                            Status::Failed => (
                                "Release build failed".into(),
                                "See Releases in the dashboard for the build status.",
                            ),
                            Status::Unverified => (
                                "Windows installer unavailable".into(),
                                "Check Releases in the dashboard for a verified installer.",
                            ),
                            Status::Unavailable => (
                                "Update status unavailable".into(),
                                "Refresh the release in the dashboard and try again.",
                            ),
                        };
                        self.end(Some((&title, detail)));
                    }
                    _ => self.end(Some((
                        "Homelab couldn’t update",
                        "Check your computer pairing and home network, then try again.",
                    ))),
                }
            }
            _ => {
                if self.install_after_stop {
                    self.install();
                    return;
                }
                if self.blocked {
                    return;
                }
                let success = matches!(result, Some(Output::Presence)) && !stopped;
                let message = match op {
                    Operation::Pair(_) if success => "Paired",
                    Operation::Pair(_) => {
                        "Pairing was not confirmed. Revoke the ticket in Settings before trying again."
                    }
                    Operation::Forget if success => {
                        if let Some(pc) = self.computer {
                            let _ = super::installation::chat_computer(pc, false);
                        }
                        self.computer = None;
                        "Local pairing removed. Revoke the computer in Settings too."
                    }
                    Operation::Forget => "The local pairing could not be removed.",
                    _ if stopped => "Disconnected",
                    _ if self.computer.is_none() => "Pair this computer in Settings.",
                    _ => {
                        "Connection ended. Check your home network or Meshnet and reconnect."
                    }
                };
                self.message = message.into();
                if let Operation::Pair(chat) = op
                    && success
                    && !self.closing
                {
                    if chat && let Some(id) = self.computer {
                        // Only the local pairing flow can opt in here. A normal
                        // reconnect never upgrades an existing pairing.
                        let _ = super::installation::chat_computer(id, true);
                    }
                    let _ = self.connect(Operation::Run, None);
                }
            }
        }
    }
}
