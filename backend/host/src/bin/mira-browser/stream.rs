//! The live picture of the selected tab, sent as Chromium's own screencast frames.
//!
//! A viewer is a `mira-browser stream <mode>` process the host starts in this guest. It
//! joins the worker over a private socket, and the worker speaks one small framed protocol
//! with it: a four-byte length, one byte for the kind, then the body.
use super::{input::Operator, pipe::Cdp};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, Permissions},
    io::{self, Read, Write},
    net::Shutdown,
    os::{
        fd::AsFd,
        unix::{
            fs::PermissionsExt,
            net::{UnixListener, UnixStream},
        },
    },
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const SOCKET: &str = "/tmp/mira-browser.sock";
/// A picture larger than this is skipped. The next one replaces it.
const PICTURE: usize = 2 << 20;
/// The JPEG quality and the divisor of the size a tab is drawn with. A picture beyond
/// the limit moves the tab one step down, so a busy page at a large size still shows.
const DETAIL: [(u8, u32); 4] = [(80, 1), (55, 1), (35, 1), (35, 2)];
/// Chromium gets its next frame no sooner than this after the last, about 30 a second.
const PACE: Duration = Duration::from_millis(33);
/// With nobody watching, one picture a second keeps the latest at hand: for the next
/// viewer, and for a page that stops answering because it waits in a dialog.
const IDLE: Duration = Duration::from_secs(1);
/// Chromium sends no first frame for a still page it has drawn before. After this long
/// without one, the worker takes a picture itself.
const FIRST: Duration = Duration::from_millis(300);
/// Pictures a viewer may have received without confirming that it drew them.
const UNDRAWN: u32 = 2;
/// A viewer that confirms nothing still gets the newest picture this often.
const RELEASE: Duration = Duration::from_secs(1);
const CONNECTIONS: usize = 8;

pub(super) const HELLO: u8 = 1;
const PICTURED: u8 = 2;
const STATUS: u8 = 3;
/// The console lines of the tab on show, for the operator's console panel.
const CONSOLE: u8 = 4;
/// A viewer is told of new console lines this often at most.
const CONSOLE_PACE: Duration = Duration::from_secs(1);
const DRAWN: u8 = 16;
const INPUT: u8 = 32;

fn invalid() -> io::Error {
    io::Error::other("Invalid browser stream.")
}

pub(super) struct Picture {
    sequence: u32,
    width: u16,
    height: u16,
    pub(super) jpeg: Vec<u8>,
}
#[derive(Clone, PartialEq)]
pub(super) struct Page {
    pub(super) session: String,
    pub(super) width: u32,
    pub(super) height: u32,
}
#[derive(Clone, Serialize)]
pub(super) struct Dialog {
    #[serde(skip)]
    pub(super) session: String,
    /// Names this dialog, so an answer reaches the one that was shown and no other.
    pub(super) id: u64,
    /// The site that asks, so an answer is never given to another than the one shown.
    pub(super) origin: String,
    pub(super) kind: String,
    pub(super) message: String,
    pub(super) value: String,
}
#[derive(Clone, Serialize)]
pub(super) struct Choice {
    pub(super) label: String,
    pub(super) disabled: bool,
    pub(super) group: Option<String>,
}
#[derive(Clone, Serialize)]
pub(super) struct Menu {
    pub(super) id: u64,
    #[serde(skip)]
    pub(super) session: String,
    #[serde(skip)]
    pub(super) object: String,
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) selected: i64,
    pub(super) options: Vec<Choice>,
}
/// The page actions a viewer asked for with a secondary click the page did not handle.
#[derive(Clone, Serialize)]
pub(super) struct Context {
    /// The asking viewer's own number, so no other viewer opens the menu.
    pub(super) id: u64,
    pub(super) link: Option<String>,
    pub(super) image: Option<String>,
}
#[derive(Clone, Serialize)]
struct Pointer {
    x: f64,
    y: f64,
    serial: u64,
}
/// What a viewer draws around the picture. Sent whole whenever any part changes.
#[derive(Clone, Serialize)]
struct Status {
    width: u32,
    height: u32,
    cursor: &'static str,
    agent: Option<Pointer>,
    dialog: Option<Dialog>,
    menu: Option<Menu>,
    context: Option<Context>,
    crashed: bool,
    /// Mira was kept out of this tab because the operator is entering a secret in it.
    shield: bool,
}
pub(super) enum Interaction {
    Hover,
    Change,
    Press,
}
#[derive(Serialize)]
struct Console {
    reset: bool,
    entries: Vec<homelab_browser::diagnostics::Entry>,
}
struct State {
    selected: Option<Page>,
    casting: Option<Page>,
    cast_at: Instant,
    /// The step of `DETAIL` the tab on show is drawn with.
    detail: usize,
    picture: Option<Arc<Picture>>,
    /// The last picture of each tab, for a tab that waits in a dialog and draws no new one.
    stills: HashMap<String, Arc<Picture>>,
    /// The dialog each tab waits in. Only the selected tab's is shown and answered.
    dialogs: HashMap<String, Dialog>,
    sequence: u32,
    status: Status,
    notice: u64,
    crashed: Vec<String>,
    serial: u64,
    closed: bool,
    /// How often the operator has changed each tab. What Mira saw of a tab holds only
    /// while its number stands.
    touched: HashMap<String, u64>,
    /// The tabs whose last key or press came from the operator.
    human: HashSet<String>,
    /// Tabs with a document where a secret was entered, by that document, and whether
    /// its secrets cannot be looked for.
    sealed: HashMap<String, (String, bool)>,
    /// The tab Mira acts in now. The operator's input for it waits until she is done.
    acting: Option<String>,
    /// When the operator last gave input.
    input_at: Option<Instant>,
    /// When the view last moved to another tab for Mira.
    moved_at: Option<Instant>,
}
pub(super) struct Hub {
    cdp: Arc<Cdp>,
    control: bool,
    state: Mutex<State>,
    changed: Condvar,
    /// Told when Mira's action in a tab is over.
    released: Condvar,
    acks: mpsc::Sender<(String, i64)>,
    connections: AtomicU32,
    /// What each tab reported to its console since the model last looked.
    problems: Mutex<HashMap<String, homelab_browser::diagnostics::Problems>>,
    /// Viewers that receive pictures now.
    watching: Arc<AtomicU32>,
}

fn bounded(text: &str, max: usize) -> String {
    homelab_browser::page::bounded(text, max).to_owned()
}

impl State {
    /// Keeps Chromium's screencast on the selected tab.
    fn cast(&mut self, cdp: &Cdp) {
        let wanted = if self.closed {
            None
        } else {
            self.selected.clone()
        };
        if self.casting == wanted {
            return;
        }
        if let Some(old) = self.casting.take() {
            cdp.post(Some(&old.session), "Page.stopScreencast", json!({}));
        }
        // A tab that waits in a dialog draws nothing new: its last picture stands in.
        self.picture = wanted
            .as_ref()
            .filter(|page| self.dialogs.contains_key(&page.session))
            .and_then(|page| self.stills.get(&page.session).cloned());
        self.detail = 0;
        if let Some(page) = wanted {
            self.start(cdp, page);
        }
    }
    fn start(&mut self, cdp: &Cdp, page: Page) {
        let (quality, divisor) = DETAIL[self.detail];
        cdp.post(
            Some(&page.session),
            "Page.startScreencast",
            json!({"format":"jpeg","quality":quality,"maxWidth":page.width / divisor,"maxHeight":page.height / divisor,"everyNthFrame":1}),
        );
        self.casting = Some(page);
        self.cast_at = Instant::now();
    }
    /// A picture was too large to show. The tab is drawn with less detail from here on,
    /// and the picture from before is not kept in its place.
    fn coarsen(&mut self, cdp: &Cdp) {
        self.picture = None;
        if self.detail + 1 < DETAIL.len()
            && let Some(page) = self.casting.take()
        {
            self.detail += 1;
            cdp.post(Some(&page.session), "Page.stopScreencast", json!({}));
            self.start(cdp, page);
        }
    }

    fn touched(&mut self, session: &str, typed: bool) {
        if typed {
            self.human.insert(session.to_owned());
        }
        *self.touched.entry(session.to_owned()).or_default() += 1;
        self.input_at = Some(Instant::now());
    }

    /// Shows the dialog of the selected tab, and no other tab's.
    fn show_dialog(&mut self) {
        self.status.dialog = self
            .selected
            .as_ref()
            .and_then(|page| self.dialogs.get(&page.session).cloned());
    }
}

impl Hub {
    pub(super) fn bind() -> io::Result<UnixListener> {
        match fs::remove_file(SOCKET) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => (),
        }
        let listener = UnixListener::bind(SOCKET)?;
        fs::set_permissions(SOCKET, Permissions::from_mode(0o600))?;
        Ok(listener)
    }

    pub(super) fn start(
        cdp: Arc<Cdp>,
        control: bool,
        listener: UnixListener,
    ) -> Arc<Self> {
        let (acks, due) = mpsc::channel::<(String, i64)>();
        let hub = Arc::new(Self {
            cdp,
            control,
            state: Mutex::new(State {
                selected: None,
                casting: None,
                cast_at: Instant::now(),
                detail: 0,
                picture: None,
                stills: HashMap::new(),
                dialogs: HashMap::new(),
                sequence: 0,
                status: Status {
                    width: 1280,
                    height: 800,
                    cursor: "default",
                    agent: None,
                    dialog: None,
                    menu: None,
                    context: None,
                    crashed: false,
                    shield: false,
                },
                notice: 0,
                crashed: Vec::new(),
                serial: 0,
                closed: false,
                touched: HashMap::new(),
                human: HashSet::new(),
                sealed: HashMap::new(),
                acting: None,
                input_at: None,
                moved_at: None,
            }),
            changed: Condvar::new(),
            released: Condvar::new(),
            acks,
            connections: AtomicU32::new(0),
            problems: Mutex::default(),
            watching: Arc::default(),
        });
        let (pacer, watching) = (hub.cdp.clone(), hub.watching.clone());
        thread::spawn(move || {
            let mut last = Instant::now() - PACE;
            while let Ok((session, frame)) = due.recv() {
                // In short steps, so a viewer that joins is not kept at the idle pace.
                loop {
                    let pace = if watching.load(Ordering::Acquire) > 0 {
                        PACE
                    } else {
                        IDLE
                    };
                    let left = pace.saturating_sub(last.elapsed());
                    if left.is_zero() {
                        break;
                    }
                    thread::sleep(left.min(PACE));
                }
                last = Instant::now();
                pacer.post(
                    Some(&session),
                    "Page.screencastFrameAck",
                    json!({"sessionId":frame}),
                );
            }
        });
        let first = hub.clone();
        thread::spawn(move || first.first());
        let accepting = hub.clone();
        thread::spawn(move || {
            for socket in listener.incoming() {
                let Ok(socket) = socket else { break };
                if accepting.lock().closed {
                    break;
                }
                if accepting.connections.fetch_add(1, Ordering::AcqRel)
                    >= CONNECTIONS as u32
                {
                    accepting.connections.fetch_sub(1, Ordering::AcqRel);
                    continue;
                }
                let hub = accepting.clone();
                thread::spawn(move || {
                    let _ = hub.serve(socket);
                    hub.connections.fetch_sub(1, Ordering::AcqRel);
                });
            }
        });
        hub
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // A panic elsewhere must not stop the picture: the state stays usable.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn notify(&self, mut state: MutexGuard<'_, State>) {
        state.notice += 1;
        drop(state);
        self.changed.notify_all();
    }
    pub(super) fn cdp(&self) -> &Arc<Cdp> {
        &self.cdp
    }
    pub(super) fn close(&self) {
        let mut state = self.lock();
        state.closed = true;
        self.released.notify_all();
        state.cast(&self.cdp);
        self.notify(state);
    }

    /// Called by the pipe's reader for each event. It must not wait for Chromium.
    pub(super) fn event(&self, cdp: &Cdp, message: &Value) {
        let Some(session) = message["sessionId"].as_str() else {
            return;
        };
        let p = &message["params"];
        match message["method"].as_str() {
            Some("Page.screencastFrame") => {
                if let Some(frame) = p["sessionId"].as_i64() {
                    let _ = self.acks.send((session.to_owned(), frame));
                }
                let state = self.lock();
                if state.casting.as_ref().map(|c| c.session.as_str()) != Some(session) {
                    return;
                }
                self.show(state, &p["data"]);
            }
            Some("Page.javascriptDialogOpening") => {
                let kind = p["type"].as_str().unwrap_or("alert");
                if kind == "beforeunload" {
                    // Leaving a page is the operator's or the model's own navigation.
                    cdp.post(
                        Some(session),
                        "Page.handleJavaScriptDialog",
                        json!({"accept":true}),
                    );
                    return;
                }
                cdp.block(session);
                let origin = p["url"]
                    .as_str()
                    .and_then(|u| url::Url::parse(u).ok())
                    .map(|u| u.origin().ascii_serialization())
                    .unwrap_or_default();
                let mut state = self.lock();
                state.serial += 1;
                let id = state.serial;
                state.dialogs.insert(
                    session.to_owned(),
                    Dialog {
                        session: session.to_owned(),
                        id,
                        origin: bounded(&origin, 300),
                        kind: bounded(kind, 16),
                        message: bounded(p["message"].as_str().unwrap_or(""), 2000),
                        value: bounded(p["defaultPrompt"].as_str().unwrap_or(""), 2000),
                    },
                );
                state.show_dialog();
                self.notify(state);
            }
            Some("Page.javascriptDialogClosed") => {
                cdp.unblock(session);
                let mut state = self.lock();
                if state.dialogs.remove(session).is_some() {
                    state.show_dialog();
                    self.notify(state);
                }
            }
            Some("Inspector.targetCrashed") => {
                // Its dialog went with the page.
                cdp.unblock(session);
                let mut state = self.lock();
                state.dialogs.remove(session);
                state.stills.remove(session);
                state.show_dialog();
                if !state.crashed.iter().any(|s| s == session) && state.crashed.len() < 16
                {
                    state.crashed.push(session.to_owned());
                }
                if state
                    .selected
                    .as_ref()
                    .is_some_and(|s| s.session == session)
                {
                    state.status.crashed = true;
                    self.notify(state);
                }
            }
            Some(method) if homelab_browser::diagnostics::EVENTS.contains(&method) => {
                let Ok(mut problems) = self.problems.lock() else {
                    return;
                };
                if problems.len() < 16 || problems.contains_key(session) {
                    problems
                        .entry(session.to_owned())
                        .or_default()
                        .event(method, p);
                }
            }
            _ => (),
        }
    }

    /// The problems a tab reported since this was last asked, oldest first.
    pub(super) fn problems(&self, session: &str) -> Vec<String> {
        self.problems
            .lock()
            .ok()
            .and_then(|mut problems| {
                problems
                    .get_mut(session)
                    .map(homelab_browser::diagnostics::Problems::take)
            })
            .unwrap_or_default()
    }

    /// The console lines of a tab that a viewer does not have yet. A viewer that last
    /// heard of another tab starts afresh.
    fn console(&self, session: &str, told: Option<&(String, u64)>) -> Option<Console> {
        let after = told.filter(|(tab, _)| tab == session).map(|(_, n)| *n);
        let problems = self.problems.lock().ok()?;
        let entries = problems
            .get(session)
            .map(|p| p.console(after.unwrap_or(0)))
            .unwrap_or_default();
        if entries.is_empty() && after.is_some() {
            return None;
        }
        Some(Console {
            reset: after.is_none(),
            entries,
        })
    }

    /// Makes a JPEG from Chromium the latest picture.
    fn show(&self, mut state: MutexGuard<'_, State>, data: &Value) {
        let Some(data) = data.as_str() else {
            return;
        };
        if data.len() > PICTURE.div_ceil(3) * 4 {
            state.coarsen(&self.cdp);
            return;
        }
        let Ok(jpeg) = STANDARD.decode(data) else {
            return;
        };
        if jpeg.len() > PICTURE {
            state.coarsen(&self.cdp);
            return;
        }
        let Ok(size) = imagesize::blob_size(&jpeg) else {
            return;
        };
        let (Ok(width), Ok(height)) =
            (u16::try_from(size.width), u16::try_from(size.height))
        else {
            return;
        };
        if width == 0 || height == 0 {
            return;
        }
        state.sequence = state.sequence.wrapping_add(1);
        let picture = Arc::new(Picture {
            sequence: state.sequence,
            width,
            height,
            jpeg,
        });
        if let Some(session) = state.casting.as_ref().map(|c| c.session.clone()) {
            state.stills.insert(session, picture.clone());
        }
        state.picture = Some(picture);
        drop(state);
        self.changed.notify_all();
    }
    /// Takes the first picture of a tab when its screencast sends none.
    fn first(&self) {
        loop {
            let page = {
                let mut state = self.lock();
                loop {
                    if state.closed {
                        return;
                    }
                    if state.picture.is_none()
                        && state.cast_at.elapsed() >= FIRST
                        && let Some(page) = state.casting.clone()
                    {
                        // The next attempt, if this one gives nothing.
                        state.cast_at = Instant::now() + IDLE;
                        break page;
                    }
                    state = self
                        .changed
                        .wait_timeout(state, Duration::from_millis(100))
                        .unwrap_or_else(|e| e.into_inner())
                        .0;
                }
            };
            let quality = DETAIL[self.lock().detail].0;
            let Ok(taken) = self.cdp.call(
                Some(&page.session),
                "Page.captureScreenshot",
                json!({"format":"jpeg","quality":quality,"captureBeyondViewport":false}),
                Duration::from_secs(5),
            ) else {
                continue;
            };
            let state = self.lock();
            if state.picture.is_none() && state.casting.as_ref() == Some(&page) {
                self.show(state, &taken["data"]);
            }
        }
    }

    /// The tab every viewer sees and the operator's input reaches.
    pub(super) fn select(&self, page: Page) {
        let mut state = self.lock();
        if state.selected.as_ref() == Some(&page) {
            return;
        }
        let moved = state.selected.as_ref().map(|s| s.session.as_str())
            != Some(page.session.as_str());
        if moved {
            if let Some(menu) = state.status.menu.take() {
                self.release_menu(menu);
            }
            state.status.cursor = "default";
            state.status.context = None;
            state.status.agent = None;
            state.status.crashed = false;
            state.status.shield = false;
        }
        state.status.width = page.width;
        state.status.height = page.height;
        state.selected = Some(page);
        self.released.notify_all();
        state.show_dialog();
        state.cast(&self.cdp);
        self.notify(state);
    }
    /// The sessions whose page process ended, each reported once.
    pub(super) fn crashed(&self) -> Vec<String> {
        std::mem::take(&mut self.lock().crashed)
    }
    /// The dialog the selected tab waits in.
    pub(super) fn dialog(&self) -> Option<Dialog> {
        self.lock().status.dialog.clone()
    }
    /// The dialog a tab waits in, on show or not.
    pub(super) fn dialog_of(&self, session: &str) -> Option<Dialog> {
        self.lock().dialogs.get(session).cloned()
    }
    /// The viewers that receive pictures now.
    pub(super) fn watching(&self) -> u32 {
        self.watching.load(Ordering::Acquire)
    }
    /// The operator used the tab strip, which counts as presence but changes no page.
    pub(super) fn present(&self) {
        self.lock().input_at = Some(Instant::now());
    }
    /// The view moves to another tab without the operator having asked for it.
    pub(super) fn moving(&self) {
        self.lock().moved_at = Some(Instant::now());
    }
    /// Whether that happened so recently that a key may still be meant for the old tab.
    pub(super) fn moved(&self) -> bool {
        self.lock()
            .moved_at
            .is_some_and(|at| at.elapsed() < Duration::from_millis(1500))
    }
    /// Whether the operator has given no input for this long.
    pub(super) fn quiet(&self, time: Duration) -> bool {
        self.lock().input_at.is_none_or(|at| at.elapsed() >= time)
    }
    /// The operator changed a tab: what Mira saw of it no longer holds.
    pub(super) fn touch(&self, session: &str) {
        self.touched(session, false);
    }
    /// Counts the operator's input in a tab and, in the same step, marks typing there.
    pub(super) fn touched(&self, session: &str, typed: bool) {
        self.lock().touched(session, typed);
    }
    /// The operator entered a secret in this document, or (`opaque`) had the focus where
    /// the page cannot be searched for one.
    pub(super) fn seal(&self, session: &str, document: &str, opaque: bool) {
        let mut state = self.lock();
        let kept = state
            .sealed
            .get(session)
            .is_some_and(|(sealed, opaque)| sealed == document && *opaque);
        state
            .sealed
            .insert(session.to_owned(), (document.to_owned(), opaque || kept));
    }
    pub(super) fn sealed(&self, session: &str) -> Option<(String, bool)> {
        self.lock().sealed.get(session).cloned()
    }
    pub(super) fn generation(&self, session: &str) -> u64 {
        self.lock().touched.get(session).copied().unwrap_or(0)
    }
    /// Mira takes the tab as she saw it: the mark of the operator's typing goes only when
    /// nothing has reached the tab since. Input that arrived meanwhile keeps the mark.
    /// From here until `released` the operator's input for the tab waits.
    pub(super) fn taken(&self, session: &str, generation: u64) -> bool {
        let mut state = self.lock();
        if state.touched.get(session).copied().unwrap_or(0) != generation {
            return false;
        }
        state.human.remove(session);
        state.acting = Some(session.to_owned());
        true
    }
    /// Mira's action is over: the operator's input for that tab goes on.
    pub(super) fn released(&self) {
        self.lock().acting = None;
        self.released.notify_all();
    }
    /// Check the tab and record the operator's input under the same lock as `taken`.
    /// Break the input stream if the gesture can no longer be delivered safely.
    pub(super) fn input_page(&self, input: Interaction) -> io::Result<Option<Page>> {
        let state = self.lock();
        let Some(page) = state.selected.clone() else {
            return Ok(None);
        };
        let (mut state, _) = self
            .released
            .wait_timeout_while(state, Duration::from_secs(3), |s| {
                !s.closed
                    && s.selected.as_ref() == Some(&page)
                    && s.acting.as_ref() == Some(&page.session)
            })
            .unwrap_or_else(|e| e.into_inner());
        if state.closed || state.selected.as_ref() != Some(&page) {
            return Err(io::ErrorKind::ConnectionAborted.into());
        }
        if state.acting.as_ref() == Some(&page.session) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        match input {
            Interaction::Hover => (),
            Interaction::Change => state.touched(&page.session, false),
            Interaction::Press => state.touched(&page.session, true),
        }
        Ok(Some(page))
    }
    pub(super) fn human(&self, session: &str) -> bool {
        self.lock().human.contains(session)
    }
    /// Tells the viewers of a tab that Mira is kept out of it, or no longer is.
    pub(super) fn shield(&self, session: &str, on: bool) {
        let mut state = self.lock();
        if state
            .selected
            .as_ref()
            .is_some_and(|p| p.session == session)
            && state.status.shield != on
        {
            state.status.shield = on;
            self.notify(state);
        }
    }
    fn waits(&self, session: &str) -> bool {
        self.lock().dialogs.contains_key(session)
    }
    /// The last picture of a tab, which still shows a page that waits in a dialog.
    fn still(&self, session: &str) -> Option<Arc<Picture>> {
        self.lock().stills.get(session).cloned()
    }
    /// Forgets the dialog and the problems of a tab that is gone.
    pub(super) fn keep(&self, open: impl Fn(&str) -> bool) {
        if let Ok(mut problems) = self.problems.lock() {
            problems.retain(|session, _| open(session));
        }
        let mut state = self.lock();
        state.sealed.retain(|session, _| open(session));
        state.stills.retain(|session, _| open(session));
        state.touched.retain(|session, _| open(session));
        state.human.retain(|session| open(session));
        let before = state.dialogs.len();
        state.dialogs.retain(|session, _| {
            let kept = open(session);
            if !kept {
                self.cdp.unblock(session);
            }
            kept
        });
        if state.dialogs.len() != before {
            state.show_dialog();
            self.notify(state);
        }
    }
    /// Dismisses the dialog a tab waits in, as leaving its page would.
    pub(super) fn dismiss(&self, session: &str) {
        if !self.waits(session) {
            return;
        }
        self.cdp.post(
            Some(session),
            "Page.handleJavaScriptDialog",
            json!({"accept":false}),
        );
        let until = Instant::now() + Duration::from_secs(2);
        let mut state = self.lock();
        while state.dialogs.contains_key(session) && Instant::now() < until {
            state = self
                .changed
                .wait_timeout(state, Duration::from_millis(50))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
    /// Where the model's pointer is, in CSS pixels of its tab. Only the viewers of that
    /// tab see it.
    pub(super) fn agent(&self, session: &str, x: f64, y: f64) {
        let mut state = self.lock();
        if state.selected.as_ref().is_none_or(|p| p.session != session) {
            return;
        }
        state.serial += 1;
        state.status.agent = Some(Pointer {
            x,
            y,
            serial: state.serial,
        });
        self.notify(state);
    }
    pub(super) fn cursor(&self, page: &Page, cursor: &'static str) {
        let mut state = self.lock();
        if state.selected.as_ref() == Some(page) && state.status.cursor != cursor {
            state.status.cursor = cursor;
            self.notify(state);
        }
    }
    pub(super) fn open_menu(&self, page: &Page, mut menu: Menu) {
        let mut state = self.lock();
        if state.selected.as_ref() != Some(page) {
            drop(state);
            self.release_menu(menu);
            return;
        }
        state.serial += 1;
        menu.id = state.serial;
        if let Some(old) = state.status.menu.replace(menu) {
            self.release_menu(old);
        }
        self.notify(state);
    }
    pub(super) fn release_menu(&self, menu: Menu) {
        self.cdp.post(
            Some(&menu.session),
            "Runtime.releaseObject",
            json!({"objectId":menu.object}),
        );
    }
    pub(super) fn context(&self, page: &Page, context: Context) {
        let mut state = self.lock();
        if state.selected.as_ref() != Some(page) {
            return;
        }
        state.status.context = Some(context);
        self.notify(state);
    }
    pub(super) fn take_menu(&self, id: u64) -> Option<Menu> {
        let mut state = self.lock();
        if state.status.menu.as_ref().is_none_or(|m| m.id != id) {
            return None;
        }
        let menu = state.status.menu.take();
        self.notify(state);
        menu
    }

    fn serve(self: &Arc<Self>, mut socket: UnixStream) -> io::Result<()> {
        socket.set_read_timeout(Some(Duration::from_secs(2)))?;
        socket.set_write_timeout(Some(Duration::from_secs(10)))?;
        let mut mode = [0];
        socket.read_exact(&mut mode)?;
        let (pictures, input) = match mode[0] {
            b'v' => (true, false),
            b'i' => (false, true),
            b'c' => (true, true),
            _ => return Err(invalid()),
        };
        if input && !self.control {
            return Err(invalid());
        }
        socket.set_read_timeout(None)?;
        send(&mut socket, HELLO, &[br#"{"version":1}"#])?;
        let drawn = Arc::new(AtomicU32::new(0));
        let gone = Arc::new(AtomicBool::new(false));
        let reader = {
            let (hub, drawn, gone) = (self.clone(), drawn.clone(), gone.clone());
            let mut socket = socket.try_clone()?;
            thread::spawn(move || {
                let mut operator = input.then(|| Operator::new(hub.clone()));
                let _ = (|| -> io::Result<()> {
                    let mut body = Vec::new();
                    loop {
                        let mut head = [0; 5];
                        socket.read_exact(&mut head)?;
                        let size = u32::from_be_bytes(head[..4].try_into().expect("size"))
                            as usize;
                        if !(1..=65_536).contains(&size) {
                            return Err(invalid());
                        }
                        body.resize(size - 1, 0);
                        socket.read_exact(&mut body)?;
                        match (head[4], operator.as_mut()) {
                            (DRAWN, _) if pictures && body.len() == 4 => {
                                drawn.fetch_add(1, Ordering::AcqRel);
                                hub.changed.notify_all();
                            }
                            (INPUT, Some(operator)) => operator.handle(&body)?,
                            _ => return Err(invalid()),
                        }
                    }
                })();
                gone.store(true, Ordering::Release);
                hub.changed.notify_all();
            })
        };
        let result = if pictures {
            self.pictures(&mut socket, &drawn, &gone)
        } else {
            Ok(())
        };
        if result.is_err() || pictures {
            // Ends the reader, and with it the operator's held buttons.
            let _ = socket.shutdown(Shutdown::Both);
        }
        let _ = reader.join();
        result
    }

    fn pictures(
        &self,
        socket: &mut UnixStream,
        drawn: &AtomicU32,
        gone: &AtomicBool,
    ) -> io::Result<()> {
        self.watching.fetch_add(1, Ordering::AcqRel);
        let result = (|| -> io::Result<()> {
            let (mut sent, mut last, mut notice) = (0u32, None, None);
            let mut at = Instant::now();
            // The tab and the last console line this viewer was told of, and when.
            let mut told: Option<(String, u64)> = None;
            let mut paced: Option<Instant> = None;
            loop {
                let (picture, status, console) = {
                    let mut state = self.lock();
                    loop {
                        if state.closed || gone.load(Ordering::Acquire) {
                            return Ok(());
                        }
                        let waiting = sent.wrapping_sub(drawn.load(Ordering::Acquire));
                        let picture = state.picture.clone().filter(|p| {
                            Some(p.sequence) != last
                                && (waiting < UNDRAWN || at.elapsed() >= RELEASE)
                        });
                        let status =
                            (notice != Some(state.notice)).then(|| state.status.clone());
                        let console = state
                            .selected
                            .as_ref()
                            .filter(|_| paced.is_none_or(|t| t.elapsed() >= CONSOLE_PACE))
                            .and_then(|page| {
                                let lines = self.console(&page.session, told.as_ref())?;
                                Some((page.session.clone(), lines))
                            });
                        if picture.is_some() || status.is_some() || console.is_some() {
                            notice = Some(state.notice);
                            break (picture, status, console);
                        }
                        state = self
                            .changed
                            .wait_timeout(state, Duration::from_millis(250))
                            .unwrap_or_else(|e| e.into_inner())
                            .0;
                    }
                };
                if let Some(status) = status {
                    send(socket, STATUS, &[&serde_json::to_vec(&status)?])?;
                }
                if let Some((session, lines)) = console {
                    let newest = lines.entries.last().map_or(0, |line| line.n);
                    send(socket, CONSOLE, &[&serde_json::to_vec(&lines)?])?;
                    told = Some((session, newest));
                    paced = Some(Instant::now());
                }
                if let Some(picture) = picture {
                    let mut head = [0; 8];
                    head[..4].copy_from_slice(&picture.sequence.to_be_bytes());
                    head[4..6].copy_from_slice(&picture.width.to_be_bytes());
                    head[6..].copy_from_slice(&picture.height.to_be_bytes());
                    send(socket, PICTURED, &[&head, &picture.jpeg])?;
                    last = Some(picture.sequence);
                    if sent.wrapping_sub(drawn.load(Ordering::Acquire)) >= UNDRAWN {
                        // Released without a confirmation: start counting afresh.
                        sent = drawn.load(Ordering::Acquire);
                    }
                    sent = sent.wrapping_add(1);
                    at = Instant::now();
                }
            }
        })();
        self.watching.fetch_sub(1, Ordering::AcqRel);
        result
    }
}

fn send(socket: &mut UnixStream, kind: u8, parts: &[&[u8]]) -> io::Result<()> {
    let size = 1 + parts.iter().map(|p| p.len()).sum::<usize>();
    let mut header = [0; 5];
    header[..4]
        .copy_from_slice(&u32::try_from(size).map_err(|_| invalid())?.to_be_bytes());
    header[4] = kind;
    socket.write_all(&header)?;
    for part in parts {
        socket.write_all(part)?;
    }
    Ok(())
}

/// A still of a tab for the model, as PNG or, when that is too large, JPEG.
pub(super) fn snapshot(
    browser: &mut super::pipe::Browser,
    session: &str,
) -> io::Result<Value> {
    let frame = |bytes: &[u8], mime: &str, data: String| -> io::Result<Value> {
        let size = imagesize::blob_size(bytes)
            .map_err(|_| io::Error::other("Invalid browser image."))?;
        if !(1..=8192).contains(&size.width) || !(1..=8192).contains(&size.height) {
            return Err(io::Error::other("Invalid browser frame dimensions."));
        }
        Ok(json!({"width":size.width,"height":size.height,"mediaType":mime,"data":data}))
    };
    // A page that waits in a dialog cannot be captured. Its last picture still shows it,
    // and a page that never drew one is shown as a single blank dot: the model can still
    // answer the dialog either way.
    let held = |browser: &super::pipe::Browser| match browser.hub().still(session) {
        Some(picture) => {
            frame(&picture.jpeg, "image/jpeg", STANDARD.encode(&picture.jpeg))
        }
        None => Ok(homelab_browser::page::blank()),
    };
    if browser.hub().waits(session) {
        return held(browser);
    }
    for (format, quality, mime) in [
        ("png", None, "image/png"),
        ("jpeg", Some(80), "image/jpeg"),
        ("jpeg", Some(45), "image/jpeg"),
    ] {
        let mut params = json!({"format":format,"captureBeyondViewport":false});
        if let Some(quality) = quality {
            params["quality"] = json!(quality);
        }
        let mut result =
            match browser.call(Some(session), "Page.captureScreenshot", params) {
                Ok(result) => result,
                // The dialog opened while the picture was being taken.
                Err(error) if homelab_browser::page::waits(&error) => {
                    return held(browser);
                }
                Err(error) => return Err(error),
            };
        let Value::String(data) = result["data"].take() else {
            return Err(io::Error::other("Browser capture failed."));
        };
        if data.len() > PICTURE.div_ceil(3) * 4 {
            continue;
        }
        let bytes = STANDARD
            .decode(&data)
            .map_err(|_| io::Error::other("Invalid browser image."))?;
        if bytes.len() <= PICTURE {
            return frame(&bytes, mime, data);
        }
    }
    Err(io::Error::other("Browser frame is too large."))
}

// Copy as soon as read returns. A Linux socket-to-pipe splice can hold the stdout pipe
// lock while it waits for the next message, blocking the client that reads the greeting.
fn forward(mut source: impl Read, mut destination: impl Write) -> io::Result<()> {
    let mut buffer = [0; 32768];
    loop {
        match source.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(n) => destination.write_all(&buffer[..n])?,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        }
    }
}

/// The process the host starts for one viewer: standard input and output joined to the worker.
pub(super) fn relay(mode: &str) -> io::Result<()> {
    let mode = match mode {
        "view" => b'v',
        "input" => b'i',
        "control" => b'c',
        _ => return Err(io::Error::other("unsupported stream mode")),
    };
    let mut socket = UnixStream::connect(SOCKET)?;
    socket.write_all(&[mode])?;
    let to_worker = socket.try_clone()?;
    let from_worker = socket.try_clone()?;
    let input = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    let output = File::from(io::stdout().as_fd().try_clone_to_owned()?);
    let (sent, closed) = mpsc::channel();
    let received = sent.clone();
    // Docker provides independent pipes. Either peer disconnect must end input ownership,
    // even if the other pipe is blocked while the network or viewer disappears.
    thread::spawn(move || {
        let _ = forward(input, to_worker);
        let _ = sent.send(());
    });
    thread::spawn(move || {
        let _ = forward(from_worker, output);
        let _ = received.send(());
    });
    let _ = closed.recv();
    socket.shutdown(Shutdown::Both)
}
