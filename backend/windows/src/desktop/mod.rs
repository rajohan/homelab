//! The per-user Windows app renders the live dashboard and owns local OS integration.
use homelab_browser::wire::desktop as wire;
mod activation;
mod installation;
mod page;
mod placement;
mod process;
mod protocol;
mod setup;
mod slot;
mod state;
mod update;
mod window;

use crate::{browser::surface, dialog::LocalDialog, view::wide};
use page::{Dashboard, Destination};
use process::{Notice, Operation};
use protocol::{Action, Request};
use serde_json::{Value, json};
use state::State;
use std::{
    error::Error,
    io::{self, BufRead, IsTerminal, Read},
    path::PathBuf,
    sync::mpsc,
    thread,
};
use uuid::Uuid;
use windows::Win32::Foundation::HWND;
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::Gdi::{CreateRectRgn, DeleteObject, SetWindowRgn},
    System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
    UI::{
        HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
        },
        WindowsAndMessaging::*,
    },
};
type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;
enum Event {
    Navigating,
    External(String),
    Request(u64, Request),
    Verified(u64),
    Clip(u64, [i32; 4]),
    PageReady(u64),
    Unavailable(u64, bool),
    Geometry(slot::Measurement),
    Attached(u64, u32),
    Detached(u64),
    Address(u64),
    Process(u64, Operation, Notice),
    InstallProgress(u32, u8),
    Installed(String, io::Result<bool>),
    SetupFinished(setup::Outcome),
    SetupChecked(wire::SetupReport),
    Decision(String),
    DialogFailed,
    DialogDeadline,
    Close,
    SessionChanged(bool),
    Resize,
    Activate,
    Command(u16),
    Check,
    TaskbarCreated,
    VerifySize,
    CancelVerification,
    Menu,
}
#[derive(Clone)]
struct Events {
    hwnd: usize,
    send: mpsc::Sender<Event>,
}
impl Events {
    fn push(&self, e: Event) {
        if self.send.send(e).is_ok() {
            unsafe {
                PostMessageW(self.hwnd as _, window::WAKE, 0, 0);
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Failure {
    Offline,
    Crashed,
    RuntimeMissing,
    Initialization,
}

impl Failure {
    fn message(self) -> (&'static str, &'static str) {
        match self {
            Self::Offline => (
                "Can’t reach Homelab",
                "Connect this PC to your home network or Meshnet, then try again.",
            ),
            Self::Crashed => (
                "The app view stopped",
                "Your work continues on the server. Reopen the dashboard to reconnect.",
            ),
            Self::RuntimeMissing => (
                "Install WebView2 to open Homelab",
                "Homelab uses Microsoft Edge WebView2 to display your dashboard. Install the runtime, then try again.",
            ),
            Self::Initialization => (
                "Homelab couldn’t open",
                "Check the Windows app installation, then try again.",
            ),
        }
    }
}

struct App {
    page: Option<Dashboard>,
    destination: Destination,
    slot: slot::Slot,
    dialog: Option<LocalDialog>,
    dialog_fallback: bool,
    displayed: Option<Value>,
    page_ready: bool,
    page_attempt: u64,
    failure: Option<Failure>,
    state: State,
    win: window::Window,
    events: Events,
    profile: PathBuf,
}
impl App {
    fn open(&mut self) {
        self.slot.close();
        self.page.take();
        self.page_ready = false;
        self.failure = None;
        self.page_attempt += 1;
        self.dialog_fallback = false;
        self.render();
        if self.state.dialog.model.is_none() {
            self.win
                .recover("Opening Homelab", "Connecting to your dashboard…", &[]);
        }
        match Dashboard::open(
            self.win.id,
            &self.profile,
            self.destination,
            self.page_attempt,
            self.events.clone(),
        ) {
            Ok(view) => self.page = Some(view),
            Err(err) => {
                // WebView2 reports ERROR_FILE_NOT_FOUND when no Evergreen runtime is installed.
                let missing = match err.downcast_ref::<webview2_com::Error>() {
                    Some(webview2_com::Error::WindowsError(e)) => {
                        e.code().0 == 0x80070002_u32 as i32
                    }
                    _ => err
                        .downcast_ref::<windows::core::Error>()
                        .is_some_and(|e| e.code().0 == 0x80070002_u32 as i32),
                };
                self.failure = Some(if missing {
                    Failure::RuntimeMissing
                } else {
                    Failure::Initialization
                });
                self.render();
            }
        }
    }
    fn recover(&mut self) {
        if let Some(p) = &self.page {
            p.display(false, false);
        }
        self.slot.close();
        self.page_ready = false;
        if let Some(failure) = self.failure {
            let (title, detail) = failure.message();
            let actions: &[(u16, &str)] = if failure == Failure::RuntimeMissing {
                &[
                    (window::RUNTIME, "Get WebView2"),
                    (window::RETRY, "Try again"),
                ]
            } else {
                &[(window::RETRY, "Try again")]
            };
            self.win.recover(title, detail, actions);
        }
    }
    fn render(&mut self) {
        self.win.update(&self.state);
        // A shell operation temporarily overlays an offline dashboard. Closing it
        // restores the recovery dialog for the same page attempt.
        let model = self.state.dialog.model.clone().or_else(|| {
            let failure = self.failure?;
            let (title, detail) = failure.message();
            Some(json!({"kind":"recovery","session":self.page_attempt,"revision":self.page_attempt,
                "offline":failure == Failure::Offline,"title":title,"detail":detail}))
        });
        let changed = model != self.displayed;
        if model.is_some() && changed {
            if self.displayed.is_none() {
                self.slot.close();
            }
            let runtime_missing = self.failure == Some(Failure::RuntimeMissing)
                && self.state.dialog.model.is_none();
            if self.dialog.is_none() && !self.dialog_fallback && !runtime_missing {
                let ready = self.events.clone();
                let failed = self.events.clone();
                self.dialog = LocalDialog::create(
                    self.win.id,
                    &self.profile.join("WebView2.LocalUI"),
                    move |v| ready.push(Event::Decision(v)),
                    move || failed.push(Event::DialogFailed),
                )
                .ok();
                if self.dialog.is_none() {
                    self.dialog_fallback = true;
                } else {
                    self.win.timer(false);
                }
            }
            if !runtime_missing && let (Some(d), Some(v)) = (&self.dialog, &model) {
                self.win.clear();
                if d.resize(self.win.bounds())
                    .and_then(|()| d.present(v))
                    .and_then(|()| d.show(true))
                    .is_err()
                {
                    self.events.push(Event::DialogFailed);
                } else if let Some(p) = &self.page {
                    // Showing the local WebView can create a new sibling window.
                    // Stack the dashboard behind it before accepting any input.
                    p.display(self.page_ready, false);
                }
            } else if self.state.dialog.model.is_none() {
                if let Some(d) = &self.dialog {
                    let _ = d.show(false);
                }
                self.recover();
            } else if let Some(v) = &model {
                if let Some(p) = &self.page {
                    p.display(false, false);
                }
                let buttons = match v["kind"].as_str() {
                    Some("offer") => vec![
                        (window::DISMISS, "Later"),
                        (window::ACCEPT, "Update and reopen"),
                    ],
                    Some("progress") => vec![(window::DISMISS, "Hide")],
                    _ => vec![(window::DISMISS, "Done")],
                };
                self.win.recover_dialog(
                    v["title"].as_str().unwrap_or("Homelab"),
                    v["detail"].as_str().unwrap_or(""),
                    &buttons,
                    v["kind"] == "notice",
                );
            }
        } else if changed {
            if let Some(d) = &self.dialog {
                let _ = d.show(false);
                let _ = d.present(&Value::Null);
            }
            if self.page_ready {
                self.win.clear();
                if let Some(p) = &self.page {
                    p.display(true, true);
                    unsafe {
                        let _=p.view.controller.MoveFocus(webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                    }
                    browser_event(p, wire::NativeEvent::PresentationChanged);
                }
            }
        }
        self.displayed = model;
    }
    fn bounds(&self) {
        if let Some(p) = &self.page {
            let _ = p.resize(self.win.bounds());
        }
        if let Some(d) = &self.dialog {
            let _ = d.resize(self.win.bounds());
        }
        self.win.layout();
    }
    fn command(&mut self, cmd: u16) {
        match cmd {
            window::OPEN | window::SETTINGS | window::UPDATE => {
                self.win.restore();
                if cmd == window::SETTINGS {
                    self.destination = Destination::Computers;
                }
                // A tray-only launch must start on the requested page. Starting
                // Chat first would race two navigations and the sign-in redirect.
                let needs_page = match &self.page {
                    None => true,
                    Some(p) if cmd == window::SETTINGS => unsafe {
                        p.view
                            .core
                            .Navigate(&wide(&self.destination.url()))
                            .is_err()
                    },
                    Some(_) => false,
                };
                if needs_page {
                    self.open();
                }
                if cmd == window::UPDATE {
                    self.state.update();
                }
            }
            window::CONNECT => {
                if self.state.busy() {
                    self.state.stop();
                } else {
                    let _ = self.state.connect(Operation::Run, None);
                }
            }
            window::EXIT => self.state.close(),
            window::RETRY => self.open(),
            window::RUNTIME => window::open_url(
                "https://developer.microsoft.com/microsoft-edge/webview2/#download-section",
            ),
            window::DISMISS | window::ACCEPT if self.dialog_fallback => {
                let d = &self.state.dialog;
                self.state.decision(&if cmd == window::ACCEPT {
                    format!("accept:{}", d.revision)
                } else {
                    format!("dismiss:{}", d.session)
                });
            }
            _ => (),
        }
    }
    fn reply(
        &self,
        document: u64,
        id: Uuid,
        error: Option<&str>,
        extra: impl FnOnce(&mut wire::State),
    ) {
        let Some(p) = &self.page else {
            return;
        };
        if !p.current(document) {
            return;
        }
        let mut state = self.state.snapshot();
        extra(&mut state);
        p.post(json!(wire::Reply {
            kind: wire::DesktopType::Desktop,
            protocol: Default::default(),
            id,
            error,
            state
        }));
    }
    fn browser_reply(&self, doc: u64, id: Uuid) {
        self.reply(doc, id, None, |s| {
            s.browser_attached = Some(self.slot.attached())
        });
    }
    fn inspect_setup(&mut self, refresh: bool) -> std::result::Result<(), &'static str> {
        if !self.page_ready || !self.win.visible() || !self.state.can_setup() {
            return Ok(());
        }
        let computer = self.state.setup_computer();
        self.state
            .inspection
            .start(self.events.clone(), computer, refresh, None)
    }
    fn verify_ssh(
        &mut self,
        computer: Uuid,
        fingerprint: String,
        hosts: Vec<String>,
    ) -> std::result::Result<(), &'static str> {
        if !self.page_ready
            || !self.win.visible()
            || !self.state.can_setup()
            || self.state.setup_computer() != Some(computer)
        {
            return Err("Reconnect this PC to verify SSH access.");
        }
        self.state.inspection.start(
            self.events.clone(),
            Some(computer),
            true,
            Some((fingerprint, hosts)),
        )
    }
    fn start_setup(
        &mut self,
        computer: Option<Uuid>,
    ) -> std::result::Result<(), &'static str> {
        if !self.page_ready
            || !self.win.visible()
            || !self.state.can_setup()
            || self.state.inspection.busy()
            || unsafe { GetForegroundWindow() } != self.win.id.0
        {
            return Err(
                "Open Homelab on this PC and finish any current operation first.",
            );
        }
        if let Some(id) = computer
            && (self.state.computer != Some(id) || !self.state.can_stop())
        {
            return Err("Connect this PC before setting up SSH.");
        }
        let desktop = crate::browser::ready_desktop()
            .map_err(|_| "Unlock this PC before starting setup.")?;
        let handle = self.win.id.0 as usize;
        let events = self.events.clone();
        thread::Builder::new()
            .name("windows-setup".to_owned())
            .spawn(move || {
                let result = setup::run(handle, desktop, computer);
                events.push(Event::SetupFinished(result));
            })
            .map_err(|_| "Windows setup could not start.")?;
        self.state.setup = setup::Status::Running(if computer.is_some() {
            "Complete SSH setup on this PC."
        } else {
            "Complete the NAS connection in Windows."
        });
        Ok(())
    }
    fn request(&mut self, doc: u64, request: Request) {
        let Some(page) = &self.page else {
            return;
        };
        if !page.current(doc) {
            return;
        }
        let id = request.id;
        let action = request.action;
        if self.state.dialog.model.is_some()
            && !matches!(
                action,
                Action::State {}
                    | Action::Startup {}
                    | Action::HideBrowser { .. }
                    | Action::Stop {}
                    | Action::Update {}
            )
        {
            self.reply(
                doc,
                id,
                Some("Close the local dialog before starting another operation."),
                |_| {},
            );
            return;
        }
        let err = match action {
            Action::State {} => {
                self.reply(doc, id, None, |s| s.native_browser = Some(true));
                return;
            }
            Action::EmbedBrowser {
                ticket: t,
                geometry: g,
            } => {
                if self.slot.measure(page, doc, id, t, true, g).is_err() {
                    self.browser_reply(doc, id);
                }
                return;
            }
            Action::PositionBrowser {
                ticket: t,
                geometry: g,
            } => {
                if self.slot.measure(page, doc, id, t, false, g).is_err() {
                    self.browser_reply(doc, id);
                }
                return;
            }
            Action::HideBrowser { ticket: t } => {
                if self.slot.ticket() == Some(t) {
                    self.slot.close();
                }
                self.browser_reply(doc, id);
                return;
            }
            Action::AllowBrowserForeground { ticket: t } => {
                self.slot.allow_foreground(t);
                self.browser_reply(doc, id);
                return;
            }
            Action::Startup {} | Action::SetStartup { .. } => {
                let change = if let Action::SetStartup { enabled: v } = action {
                    Some(v)
                } else {
                    None
                };
                match installation::start_on_login(change) {
                    Ok(value) => self.reply(doc, id, None, |s| s.start_on_login = value),
                    Err(_) => {
                        let message = if change.is_some() {
                            "Could not change the Windows startup shortcut."
                        } else {
                            "Could not read the Windows startup shortcut."
                        };
                        self.reply(doc, id, Some(message), |_| {});
                    }
                }
                return;
            }
            Action::InspectSetup {} => self.inspect_setup(false).err(),
            Action::VerifySsh {
                computer,
                fingerprint,
                hosts,
            } => self.verify_ssh(computer, fingerprint, hosts).err(),
            Action::SetUpSsh { computer } => self.start_setup(Some(computer)).err(),
            Action::ConnectNas {} => self.start_setup(None).err(),
            Action::EditorSync {
                computer,
                grant,
                restore,
            } => {
                if self.state.computer != Some(computer) || !self.state.can_stop() {
                    Some("Connect this PC before using editor sync.")
                } else {
                    installation::editor_grant(computer, grant, restore)
                        .err()
                        .map(|_| "Could not save the editor sync preference on this PC.")
                }
            }
            Action::SetPrereleases { enabled } => {
                self.state.set_prereleases(enabled).err()
            }
            Action::Connect {} => self.state.connect(Operation::Run, None).err(),
            Action::Pair { chat: true, .. } | Action::ChatComputer { .. }
                if !self.page_ready
                    || !self.win.visible()
                    || unsafe { GetForegroundWindow() } != self.win.id.0
                    || crate::browser::ready_desktop().is_err() =>
            {
                Some("Open Homelab on the unlocked PC to set up computer use.")
            }
            Action::Pair { ticket, chat } => self
                .state
                .connect(Operation::Pair(chat), Some(ticket.0))
                .err(),
            Action::ChatComputer { computer, enabled } => {
                if self.state.computer != Some(computer)
                    || (enabled && !self.state.can_stop())
                {
                    Some("Connect this PC before enabling computer use.")
                } else {
                    installation::chat_computer(computer, enabled)
                        .err()
                        .map(|_| "Could not save the computer preference on this PC.")
                }
            }
            Action::Forget {} => self.state.connect(Operation::Forget, None).err(),
            Action::Stop {} => {
                self.state.stop();
                None
            }
            Action::Update {} if self.state.can_open_update() => {
                self.state.update();
                None
            }
            Action::Update {} => {
                Some("Finish or stop the current computer operation first.")
            }
        };
        self.reply(doc, id, err, |_| {});
    }
    fn handle(&mut self, e: Event) {
        match e {
            Event::Navigating => {
                self.slot.close();
                return;
            }
            Event::External(url) => {
                window::open_url(&url);
                return;
            }
            Event::PageReady(attempt) if attempt == self.page_attempt => {
                self.page_ready = true;
                self.destination = Destination::Chat;
                self.failure = None;
                let has_dialog = self.state.dialog.model.is_some();
                if !has_dialog {
                    self.win.clear();
                }
                if let Some(p) = &self.page {
                    p.display(!has_dialog || self.dialog.is_some(), !has_dialog);
                }
                self.bounds();
            }
            Event::Unavailable(attempt, crash) if attempt == self.page_attempt => {
                self.failure = Some(if crash {
                    Failure::Crashed
                } else {
                    Failure::Offline
                });
                self.page_ready = false;
                self.slot.close();
                if let Some(p) = &self.page {
                    p.display(false, false);
                }
            }
            Event::Request(doc, req) => self.request(doc, req),
            Event::Geometry(m) => {
                if let Some(p) = &self.page
                    && p.current(m.document)
                {
                    let (doc, id) = (m.document, m.request);
                    if self.state.dialog.model.is_some()
                        || !self.win.visible()
                        || self.slot.measured(p, m, self.win.bounds()).unwrap_or_else(
                            |_| {
                                self.slot.close();
                                true
                            },
                        )
                    {
                        self.browser_reply(doc, id);
                    }
                }
                return;
            }
            Event::Attached(g, pid) => {
                if let Ok(pending) = self.slot.acknowledge(g, pid) {
                    for (doc, id) in pending {
                        self.browser_reply(doc, id);
                    }
                } else {
                    self.slot.close();
                }
                return;
            }
            Event::Detached(g) if self.slot.same(g) => {
                let lost = self.slot.attached();
                let pending = self.slot.outstanding();
                self.slot.close();
                for (doc, id) in pending {
                    self.browser_reply(doc, id);
                }
                if lost && let Some(p) = &self.page {
                    browser_event(p, wire::NativeEvent::PresentationChanged);
                }
                return;
            }
            Event::Address(g)
                if self.slot.same(g) && self.slot.attached() && self.win.visible() =>
            {
                if let Some(p) = &self.page {
                    unsafe {
                        let _=p.view.controller.MoveFocus(webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                    }
                    browser_event(p, wire::NativeEvent::FocusAddress);
                }
                return;
            }
            Event::Resize => {
                if !self.win.visible() {
                    self.slot.close();
                }
                self.bounds();
                return;
            }
            Event::Activate => {
                self.slot.activate();
                return;
            }
            Event::Command(cmd) => self.command(cmd),
            Event::Close => self.state.close(),
            Event::SessionChanged(available) => {
                if !available {
                    self.state.session_unavailable();
                }
                self.win
                    .resume_timer(available && self.state.resume_session());
            }
            Event::Check => self.state.check(),
            Event::TaskbarCreated => {
                self.win.restore_tray();
                return;
            }
            Event::Menu => {
                let cmd = self.win.show_menu(&self.state);
                self.command(cmd);
            }
            Event::Process(n, op, result) => self.state.process(n, op, result),
            Event::Decision(s) if s.starts_with("retry:") => {
                if self.failure.is_some()
                    && self.state.dialog.model.is_none()
                    && s == format!("retry:{}", self.page_attempt)
                {
                    self.open();
                }
            }
            Event::Decision(s) => self.state.decision(&s),
            Event::InstallProgress(id, percent) => {
                self.state.install_progress(id, percent)
            }
            Event::Installed(v, result) => self.state.installed(v, result),
            Event::SetupFinished(result) => {
                self.state.setup = setup::Status::Finished(result);
                let _ = self.inspect_setup(true);
            }
            Event::SetupChecked(report) => {
                let changed = report.computer != self.state.setup_computer();
                self.state.inspection.finish(report);
                if changed {
                    let _ = self.inspect_setup(false);
                }
            }
            Event::DialogFailed => {
                self.dialog.take();
                self.dialog_fallback = true;
                self.displayed = None;
            }
            Event::DialogDeadline
                if self.dialog.as_ref().is_some_and(|d| !d.is_ready()) =>
            {
                self.events.push(Event::DialogFailed);
                return;
            }
            _ => return,
        }
        self.render();
    }
}
fn browser_event(p: &Dashboard, action: wire::NativeEvent) {
    p.post(json!(wire::Event {
        kind: wire::EventType::Browser,
        protocol: Default::default(),
        action
    }));
}

fn events(win: &mut window::Window) -> (Events, mpsc::Receiver<Event>) {
    let (send, rx) = mpsc::channel();
    let bus = Events {
        hwnd: win.id.0 as usize,
        send,
    };
    win.bind(bus.clone());
    (bus, rx)
}
fn pump(mut event: impl FnMut(Event) -> bool, rx: &mpsc::Receiver<Event>) -> Result {
    loop {
        for e in rx.try_iter() {
            if !event(e) {
                return Ok(());
            }
        }
        let mut msg = MSG::default();
        let next = unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) };
        if next < 0 {
            return Err(io::Error::last_os_error().into());
        }
        if next == 0 {
            return Ok(());
        }
        if window::dialog_key(&msg) {
            continue;
        }
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn verification(id: Uuid, parent: HWND) -> Result {
    let owner = surface::verification_parent()?;
    surface::check_panel(parent, parent, id, owner)?;
    if unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() }
        || io::stdin().is_terminal()
    {
        return Err(
            "A normal Windows session and private input pipe are required".into(),
        );
    }
    let _held = crate::installation::open()?;
    let mut win = window::Window::new(Some(parent))?;
    let (events, rx) = events(&mut win);
    let view = Dashboard::open(
        win.id,
        &crate::installation::data_directory()?,
        Destination::Verification(id),
        0,
        events.clone(),
    )?;
    let previous_size = std::cell::Cell::new(None);
    let fit = || -> Result {
        if unsafe { GetParent(win.id.0) } != parent.0 {
            return Err("Browser verification panel changed".into());
        }
        let (w, h) = surface::check_panel(parent, win.id, id, owner)?;
        if previous_size.get() == Some((w, h)) {
            return Ok(());
        }
        unsafe {
            if SetWindowPos(
                win.id.0,
                std::ptr::null_mut(),
                0,
                0,
                w,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            ) == 0
            {
                return Err(io::Error::last_os_error().into());
            }
            view.resize(win.bounds())?;
            previous_size.set(Some((w, h)));
        }
        Ok(())
    };
    fit()?;
    view.display(true, true);
    win.timer(true);
    win.restore();
    let input = events.clone();
    thread::spawn(move || {
        let mut reader = io::stdin().lock();
        loop {
            let mut bytes = Vec::new();
            if (&mut reader)
                .take(9)
                .read_until(b'\n', &mut bytes)
                .ok()
                .filter(|n| *n > 0)
                .is_none()
                || !matches!(bytes.as_slice(), b"cancel\n" | b"cancel\r\n")
            {
                break;
            }
            input.push(Event::CancelVerification);
        }
        input.push(Event::Close);
    });
    pump(
        |event| match event {
            Event::Close | Event::SessionChanged(_) | Event::Unavailable(..) => false,
            Event::Verified(seq) if view.current(seq) => false,
            Event::VerifySize => fit().is_ok(),
            Event::CancelVerification => {
                view.cancel(id);
                true
            }
            Event::Clip(seq, [x, y, w, h]) if view.current(seq) => {
                let b = win.bounds();
                let r = RECT {
                    left: x,
                    top: y,
                    right: x.saturating_add(w).min(b.right),
                    bottom: y.saturating_add(h).min(b.bottom),
                };
                if r.right > r.left && r.bottom > r.top {
                    unsafe {
                        let region = CreateRectRgn(r.left, r.top, r.right, r.bottom);
                        if !region.is_null() && SetWindowRgn(win.id.0, region, 1) == 0 {
                            DeleteObject(region);
                            return false;
                        }
                    }
                }
                true
            }
            _ => true,
        },
        &rx,
    )
}

// Independent shell errors use the same packaged React notice as update errors.
fn notice(title: &str, detail: &str) -> Result {
    let mut win = window::Window::notice()?;
    let (events, rx) = events(&mut win);
    let actions = events.clone();
    let failures = events.clone();
    let mut dialog = crate::installation::data_directory().ok().and_then(|dir| {
        LocalDialog::create(
            win.id,
            &dir.join("WebView2.LocalUI"),
            move |s| actions.push(Event::Decision(s)),
            move || failures.push(Event::DialogFailed),
        )
        .ok()
    });
    if let Some(view) = &dialog
        && (view
            .resize(win.bounds())
            .and_then(|()| {
                view.present(&json!({
                    "session":1,"revision":1,"kind":"notice","title":title,"detail":detail
                }))
            })
            .and_then(|()| view.show(true)))
        .is_err()
    {
        dialog.take();
    }
    if dialog.is_some() {
        win.timer(false);
    } else {
        win.recover_dialog(title, detail, &[(window::DISMISS, "Done")], true);
    }
    win.restore();
    pump(
        |event| {
            match event {
                Event::Close
                | Event::SessionChanged(_)
                | Event::Command(window::DISMISS) => return false,
                Event::Decision(s) if s == "dismiss:1" => return false,
                Event::Resize => {
                    if let Some(d) = &dialog {
                        let _ = d.resize(win.bounds());
                    }
                    win.layout();
                }
                Event::DialogFailed => {
                    dialog.take();
                    win.recover_dialog(title, detail, &[(window::DISMISS, "Done")], true);
                }
                Event::DialogDeadline
                    if dialog.as_ref().is_some_and(|d| !d.is_ready()) =>
                {
                    events.push(Event::DialogFailed);
                }
                _ => {}
            }
            true
        },
        &rx,
    )
}

struct Com;
impl Com {
    fn initialize() -> io::Result<Self> {
        let status =
            unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) };
        if status < 0 {
            return Err(io::Error::from_raw_os_error(status));
        }
        Ok(Self)
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

pub fn run() -> Result {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--installation-lease"] {
        return Ok(installation::lease()?);
    }
    if args == ["--check-package"] {
        installation::package(&std::env::current_exe()?)?;
        return Ok(());
    }
    let _ = unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
    };
    let _com = Com::initialize()?;
    let result = start(&args);
    if let Err(err) = &result
        && (args.is_empty() || args == ["--updated-disconnected"])
    {
        let detail = if err
            .downcast_ref::<io::Error>()
            .is_some_and(|e| e.kind() == io::ErrorKind::TimedOut)
        {
            "The running Homelab window did not respond in this Windows session."
        } else {
            "Homelab could not start. Wait for any installation to finish, then use the complete local package in your normal Windows session without administrator privileges."
        };
        let _ = notice("Homelab", detail);
    }
    result
}

fn start(args: &[String]) -> Result {
    installation::package(&std::env::current_exe()?)?;
    if let [v, id, parent] = args
        && v == "--browser-verification"
    {
        let uuid = Uuid::parse_str(id)?;
        let h = parent.parse::<usize>()?;
        if uuid.to_string() != *id || h == 0 {
            return Err("Invalid verification target".into());
        }
        return verification(uuid, HWND(h as _));
    }
    let startup = args == ["--startup"];
    if !args.is_empty() && !startup && args != ["--updated-disconnected"] {
        return Err("Unknown Homelab desktop option".into());
    }
    let Some(instance) = installation::user_instance()? else {
        if !startup {
            activation::open_existing()?;
        }
        return Ok(());
    };
    let lease = crate::installation::open()?;
    let mut win = window::Window::new(None)?;
    let (events, rx) = events(&mut win);
    let slot = slot::Slot::new(win.id, events.clone())?;
    let profile = crate::installation::data_directory()?;
    let state = State::new(lease, events.clone());
    let mut app = App {
        page: None,
        destination: Destination::Chat,
        slot,
        dialog: None,
        dialog_fallback: false,
        displayed: None,
        page_ready: false,
        page_attempt: 0,
        failure: None,
        state,
        win,
        events,
        profile,
    };
    app.win.tray()?;
    if args != ["--updated-disconnected"] {
        let _ = app.state.connect(Operation::Run, None);
    }
    app.state.check();
    if !startup {
        app.win.restore();
        app.open();
        app.bounds();
    }
    app.render();
    let app = std::rc::Rc::new(std::cell::RefCell::new(app));
    let owner = std::rc::Rc::downgrade(&app);
    let rx = std::rc::Rc::new(rx);
    let events = rx.clone();
    if let Some(frame) = &app.borrow().win.frame {
        frame.during_drag(move || {
            if let Some(app) = owner.upgrade()
                && let Ok(mut app) = app.try_borrow_mut()
            {
                for event in events.try_iter().take(32) {
                    app.handle(event);
                    if app.state.done() {
                        unsafe { PostQuitMessage(0) };
                        break;
                    }
                }
            }
        });
    }
    pump(
        |e| {
            let mut app = app.borrow_mut();
            app.handle(e);
            !app.state.done()
        },
        &rx,
    )?;
    let mut app = std::rc::Rc::into_inner(app)
        .expect("desktop window ownership")
        .into_inner();
    let installed = app.state.installed.take();
    let reconnect = app.state.reopen_connected();
    drop(app);
    drop(instance);
    if let Some(v) = installed
        && installation::relaunch(&v, reconnect).is_err()
    {
        notice(
            "Update installed",
            "Homelab was updated. Open Homelab from Start to use the new version.",
        )?;
    }
    Ok(())
}
