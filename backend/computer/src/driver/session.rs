use super::BoundedDriver;
use crate::Result;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    mem::{size_of, zeroed},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use uuid::Uuid;
use windows_sys::Win32::{
    Foundation::{FILETIME, HWND, POINT, RECT, STILL_ACTIVE},
    System::Threading::{
        GetExitCodeProcess, GetProcessTimes, OpenProcess,
        PROCESS_QUERY_LIMITED_INFORMATION,
    },
    UI::{
        Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
        WindowsAndMessaging::{
            GA_ROOT, GA_ROOTOWNER, GUITHREADINFO, GetAncestor, GetCursorPos,
            GetForegroundWindow, GetGUIThreadInfo, GetShellWindow, GetSystemMetrics,
            GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
            IsWindowVisible, SM_CXSCREEN, SM_CYSCREEN,
        },
    },
};
mod capture;
mod fields;

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    View,
    Control,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Window {
    scope: Option<String>,
    #[serde(default)]
    edit_fields: bool,
    executable: PathBuf,
    pid: u32,
    window_id: String,
    started_at: String,
    delivery: String,
    mode: Mode,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Desktop {
    scope: String,
    display_id: String,
    delivery: String,
    mode: Mode,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Grant {
    Window(Window),
    Desktop(Desktop),
}
fn decimal(text: &str) -> Result<u64> {
    if text.starts_with('0')
        || text.len() > 20
        || !text.bytes().all(|c| c.is_ascii_digit())
    {
        return Err("Invalid native window identity.");
    }
    text.parse().map_err(|_| "Invalid native window identity.")
}
fn canonical(path: &Path) -> bool {
    let Ok(actual) = path.canonicalize() else {
        return false;
    };
    let actual = actual.to_string_lossy();
    let path = path.to_string_lossy();
    path.len() <= 4096
        && actual
            .strip_prefix(r"\\?\")
            .unwrap_or(&actual)
            .eq_ignore_ascii_case(path.strip_prefix(r"\\?\").unwrap_or(&path))
}
struct Observation {
    snapshot: String,
    size: (usize, usize),
    elements: Vec<Value>,
    /// Image type and base64 data; absent for an elements-only observation.
    image: Option<(&'static str, String)>,
}
struct Tree {
    snapshot: String,
    elements: Vec<Value>,
    /// Complete and labeled well enough to be used without an image.
    trusted: bool,
}
/// Native state that must still hold when admitted input is sent.
#[derive(Default, PartialEq)]
struct Binding {
    /// Last activity tick and foreground window. Both are zero for background
    /// delivery while the user is outside the target and its owned dialogs.
    input: u32,
    foreground: usize,
    pid: u32,
    thread: u32,
    focus: usize,
    rect: [i32; 4],
    screen: [i32; 2],
    title: Vec<u16>,
}
impl Binding {
    /// Admits typing only into the unchanged active window. A selected window
    /// must also be that window and have a focused control.
    fn allows_typing(&self, now: &Self, target: usize) -> bool {
        self == now
            && now.foreground != 0
            && (target == 0 || now.foreground == target && now.focus != 0)
    }
    /// Admits a foreground click, tolerating only that `target` was brought forward.
    fn allows_click(&self, mut now: Self, target: usize) -> bool {
        if target != 0 && now.foreground == target && self.foreground != target {
            now.foreground = self.foreground;
            // An inactive window has no focus until it is activated.
            if self.focus == 0 {
                now.focus = 0;
            }
        }
        *self == now
    }
}
/// A concurrent input event can also bring the window forward. In that
/// case even a confirmed click needs inspection. Activity never makes an
/// uncertain driver result safe to retry or restores a failed grant.
fn after_raise(
    effect: &'static str,
    before: Option<u32>,
    after: Option<u32>,
) -> &'static str {
    match (before, after) {
        (Some(a), Some(b)) if a != b => match effect {
            "confirmed" => "unverified",
            other => other,
        },
        _ => "unknown",
    }
}

/// Placement of the selected window; a change explains a failed capture.
#[derive(Clone, Copy, PartialEq)]
struct Shape {
    minimized: bool,
    rect: [i32; 4],
}
struct Admitted {
    size: (usize, usize),
    at: Instant,
    tokens: HashSet<String>,
    bound: Option<Binding>,
    fields: Option<fields::Fields>,
}
pub(super) struct Session {
    driver: BoundedDriver,
    grant: Grant,
    target: Value,
    observed: Option<Admitted>,
    capture: Option<capture::Helper>,
    /// Held for a selected window so its process ID cannot be reused.
    process: Option<OwnedHandle>,
    /// The last effect was not confirmed; the next observation needs an image.
    review: bool,
    /// A background effect is unknown; no more input is sent in this session.
    halted: bool,
}
impl Session {
    pub(super) fn open(params: Value) -> Result<Self> {
        let grant: Grant =
            serde_json::from_value(params).map_err(|_| "Invalid scoped grant.")?;
        let (state_tool, resource, target) = match &grant {
            Grant::Window(w)
                if w.scope.as_deref().unwrap_or("window") == "window"
                    && (w.delivery == "foreground"
                        || w.delivery == "background" && grant.control())
                    && (1..=i32::MAX as u32).contains(&w.pid)
                    && w.executable.is_absolute()
                    && canonical(&w.executable)
                    && decimal(&w.started_at)? > 0
                    && decimal(&w.window_id)? <= 9_007_199_254_740_991 =>
            {
                (
                    "get_window_state",
                    json!({"apps":[{"executable":w.executable,"windows":"all"}],"desktop":{"display":false}}),
                    json!({"kind":"window","pid":w.pid,"window_id":decimal(&w.window_id)?}),
                )
            }
            Grant::Desktop(d)
                if d.scope == "desktop"
                    && d.display_id == "primary"
                    && d.delivery == "foreground" =>
            {
                (
                    "get_desktop_state",
                    json!({"apps":[],"desktop":{"display":true}}),
                    json!({"kind":"desktop","display_id":"primary"}),
                )
            }
            _ => return Err("Invalid local device target."),
        };
        let process = match &grant {
            Grant::Window(w) => Some(open_process(w.pid)?),
            Grant::Desktop(_) => None,
        };
        let mut tools = vec![state_tool];
        if grant.control() {
            tools.push("click");
            // The driver has no background delivery option for text.
            if !grant.background() {
                tools.push("type_text");
            }
        }
        let manifest = json!({"version":3,"expires_after":"5m","idle_timeout":"1m","allow":{"tools":tools},"resources":resource});
        let mut session = Self {
            driver: BoundedDriver::open(&manifest, 300)?,
            grant,
            target,
            observed: None,
            capture: None,
            process,
            review: false,
            halted: false,
        };
        // Consent is active. Prepare the private graphics device while the
        // first command travels. Only observe can request an actual frame.
        if let Grant::Window(w) = &session.grant
            && !session.shape(w)?.minimized
        {
            capture::Helper::ensure(&mut session.capture, w)?;
        }
        Ok(session)
    }
    pub(super) fn close(&mut self) -> Result<()> {
        self.observed = None;
        self.capture = None;
        self.driver.native.shutdown()
    }
    pub(super) fn execute(
        &mut self,
        method: &str,
        params: Value,
        stop: &Arc<AtomicBool>,
    ) -> Result<Value> {
        let observation = self.observed.take();
        let elements_only = params == json!({"elementsOnly":true});
        let compact = params == json!({"compact":true})
            && self.grant.background()
            && matches!(&self.grant, Grant::Window(w) if w.edit_fields);
        if method == "observe" && (elements_only || compact || params == json!({})) {
            // Taken before the read, so changes during it also invalidate input.
            let bound = if self.grant.control() {
                self.binding()
            } else {
                None
            };
            let fast = bound.as_ref().filter(|_| elements_only && !self.review);
            let mut o = match &self.grant {
                Grant::Desktop(_) => self.desktop(stop)?,
                Grant::Window(w) => {
                    let mut helper = self.capture.take();
                    let unavailable = || {
                        if !input_desktop() || stop.load(Ordering::Acquire) {
                            return Err("Window-only capture is unavailable.");
                        }
                        Ok(json!({"unavailable":"window"}))
                    };
                    // A direct-chat window may close between the input
                    // receipt and its readback. Never bind a reused handle.
                    let before = match self.shape(w) {
                        Ok(shape) => shape,
                        Err(_) if w.edit_fields => {
                            self.process = None;
                            return unavailable();
                        }
                        Err(error) => return Err(error),
                    };
                    let observed = if before.minimized {
                        Ok(None)
                    } else {
                        self.window(
                            w,
                            &mut helper,
                            fast,
                            compact || (elements_only && w.edit_fields),
                            stop,
                        )
                    };
                    let now = match self.shape(w) {
                        Ok(shape) => shape,
                        Err(_) if w.edit_fields => {
                            self.process = None;
                            return unavailable();
                        }
                        Err(error) => return Err(error),
                    };
                    // A moving target never yields pixels or input handles.
                    // Keep only a clean helper for this exact process.
                    if observed.is_ok() && !now.minimized {
                        self.capture = helper;
                    }
                    let observation = if now == before { observed? } else { None };
                    let Some(observation) = observation else {
                        return unavailable();
                    };
                    observation
                }
            };
            let desktop = matches!(self.grant, Grant::Desktop(_));
            let fields = if elements_only
                && self.grant.background()
                && let Grant::Window(w) = &self.grant
                && w.edit_fields
                && bound.is_some()
                && !self.halted
            {
                fields::Fields::observe(
                    self.grant.window_id(),
                    w.pid,
                    &mut o.elements,
                    stop,
                )
            } else {
                None
            };
            self.observed = Some(Admitted {
                at: Instant::now(),
                size: o.size,
                tokens: o
                    .elements
                    .iter()
                    .filter_map(|e| e["token"].as_str())
                    .filter(|t| t.starts_with('s'))
                    .map(str::to_owned)
                    .collect(),
                bound,
                fields,
            });
            let Some((mime, data)) = o.image else {
                return Ok(
                    json!({"snapshot":o.snapshot,"elements":o.elements,"coordinateInput":false}),
                );
            };
            self.review = false;
            return Ok(
                json!({"snapshot":o.snapshot,"width":o.size.0,"height":o.size.1,"elements":o.elements,"coordinateInput":desktop,"content":{"content":[{"type":"image","mediaType":mime,"data":data}]}}),
            );
        }
        let Some(o) = observation.filter(|o| {
            self.grant.control()
                && !self.halted
                && o.at.elapsed() <= Duration::from_secs(60)
        }) else {
            return Ok(json!({"effect":"refused"}));
        };
        let background = self.grant.background();
        let fields = params.as_object().ok_or("Invalid device arguments.")?;
        if method == "type" && background {
            let (Some(edits), Some(bound), Some(token), Some(text), Grant::Window(w)) = (
                o.fields,
                o.bound,
                params["elementToken"].as_str(),
                params["text"].as_str(),
                &self.grant,
            ) else {
                return Ok(json!({"effect":"refused"}));
            };
            if fields.len() != 2
                || text.is_empty()
                || text.contains('\0')
                || text.encode_utf16().count() > 4096
            {
                return Ok(json!({"effect":"refused"}));
            }
            let target = self.grant.window_id();
            let behind = bound.foreground != target;
            let activity = behind.then(last_input).flatten();
            let effect = edits.replace(token, text, || {
                self.shape(w).is_ok()
                    && self.binding().as_ref() == Some(&bound)
                    && input_desktop()
                    && o.at.elapsed() <= Duration::from_secs(60)
                    && !stop.load(Ordering::Acquire)
            });
            return Ok(self.record(effect, behind && foreground() == target, activity));
        }
        let (name, mut args) = match method {
            "click" if matches!(self.grant, Grant::Desktop(_)) && fields.len() == 2 => {
                let Some((x, y)) = params["x"]
                    .as_u64()
                    .zip(params["y"].as_u64())
                    .filter(|(x, y)| *x < o.size.0 as u64 && *y < o.size.1 as u64)
                else {
                    return Ok(json!({"effect":"refused"}));
                };
                ("click", json!({"x":x,"y":y}))
            }
            "click_element"
                if fields.len() == 1
                    && params["elementToken"]
                        .as_str()
                        .is_some_and(|token| o.tokens.contains(token)) =>
            {
                ("click", json!({"element_token":params["elementToken"]}))
            }
            "type"
                if !background
                    && fields.len() == 1
                    && params["text"].as_str().is_some_and(|s| {
                        !s.is_empty() && s.encode_utf16().count() <= 4096
                    }) =>
            {
                ("type_text", json!({"text":params["text"]}))
            }
            _ => return Ok(json!({"effect":"refused"})),
        };
        args["target"] = self.target.clone();
        if name == "click" {
            args["delivery_mode"] = json!(if background {
                "background"
            } else {
                "foreground"
            });
        }
        let target = self.grant.window_id();
        // Last step before delivery: any drift since the observation refuses it.
        let Some((bound, now)) = o.bound.zip(self.binding()) else {
            return Ok(json!({"effect":"refused"}));
        };
        let behind = background && now.foreground != target;
        let allowed = if name == "type_text" {
            bound.allows_typing(&now, target)
        } else if background {
            bound == now
        } else {
            bound.allows_click(now, target)
        };
        if !allowed {
            return Ok(json!({"effect":"refused"}));
        }
        // Assume the worst until the driver has answered.
        self.review = true;
        self.halted = background;
        let activity = behind.then(last_input).flatten();
        let v = self.driver.native.invoke(name, &args, stop)?;
        let raised = behind && foreground() == target;
        let action = &v["structuredContent"];
        let effect = if v["isError"] == true {
            "unknown"
        } else {
            match action["effect"].as_str() {
                Some("refused")
                    if action["delivery"].is_null() && action["evidence"].is_null() =>
                {
                    "refused"
                }
                _ if !action["error"].is_null() => "unknown",
                Some("confirmed")
                    if action["evidence"].as_array().is_some_and(|a| !a.is_empty()) =>
                {
                    "confirmed"
                }
                Some("partial")
                    if action["delivery"]["delivered_count"]
                        .as_u64()
                        .is_some_and(|count| count > 0) =>
                {
                    "partial"
                }
                Some("unverifiable" | "suspected_noop") => "unverified",
                None if name == "type_text" => "unverified",
                _ => "unknown",
            }
        };
        Ok(self.record(effect, raised, activity))
    }
    fn record(
        &mut self,
        effect: &'static str,
        raised: bool,
        activity: Option<u32>,
    ) -> Value {
        let effect = if raised {
            after_raise(effect, activity, last_input())
        } else {
            effect
        };
        self.review = raised || !matches!(effect, "confirmed" | "refused");
        self.halted = self.grant.background() && effect == "unknown";
        json!({"effect":effect})
    }
    /// Reads the current native state, or nothing if the target is gone.
    fn binding(&self) -> Option<Binding> {
        let front = foreground();
        let (window, owner) = match &self.grant {
            Grant::Window(w) => (self.grant.window_id(), Some(w.pid)),
            Grant::Desktop(_) => (front, None),
        };
        let mut now = Binding::default();
        let background = self.grant.background();
        // Without a foreground window the session may be locked or switching desktops.
        if background && front == 0 {
            return None;
        }
        // Activity in other windows does not affect background delivery.
        if !background || front == window || root_owner(front) == window {
            now.input = last_input()?;
            now.foreground = if background { window } else { front };
        }
        // SAFETY: GetSystemMetrics has no preconditions.
        now.screen =
            unsafe { [GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)] };
        if window == 0 {
            return owner.is_none().then_some(now);
        }
        let hwnd = window as HWND;
        let mut title = [0u16; 512];
        // SAFETY: Windows validates the handle, all outputs are live locals of
        // the declared size, and zero is a valid value for both structures.
        let length = unsafe {
            now.thread = GetWindowThreadProcessId(hwnd, &mut now.pid);
            if now.thread == 0 || owner.is_some_and(|pid| pid != now.pid) {
                return None;
            }
            // A minimized selected window never admits input.
            if owner.is_some() && IsIconic(hwnd) != 0 {
                return None;
            }
            let mut gui: GUITHREADINFO = zeroed();
            gui.cbSize = size_of::<GUITHREADINFO>() as u32;
            let mut rect: RECT = zeroed();
            if GetGUIThreadInfo(now.thread, &mut gui) == 0
                || GetWindowRect(hwnd, &mut rect) == 0
            {
                return None;
            }
            now.focus = gui.hwndFocus as usize;
            now.rect = [rect.left, rect.top, rect.right, rect.bottom];
            GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32)
        };
        now.title = title[..usize::try_from(length).ok()?].to_vec();
        Some(now)
    }
    /// Whether the held process has the creation time recorded in the grant.
    fn started(&self, w: &Window) -> bool {
        let Some(process) = &self.process else {
            return false;
        };
        // SAFETY: The handle is owned and every output is a live local.
        let created = unsafe {
            let mut times: [FILETIME; 4] = zeroed();
            let [created, exited, kernel, user] = &mut times;
            if GetProcessTimes(process.as_raw_handle(), created, exited, kernel, user)
                == 0
            {
                return false;
            }
            times[0]
        };
        let created =
            (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
        decimal(&w.started_at).is_ok_and(|expected| expected == created)
    }
    /// Reads the window's shape, or fails unless it is still the visible top-level
    /// window of the exact held process. Window handles are session-local, so the
    /// owner check also proves that the process is in this login session.
    fn shape(&self, w: &Window) -> Result<Shape> {
        let gone = "Selected window is no longer available.";
        let process = self.process.as_ref().ok_or(gone)?;
        if !self.started(w) {
            return Err(gone);
        }
        let hwnd = self.grant.window_id() as HWND;
        let (mut pid, mut status) = (0, 0);
        // SAFETY: The process handle is owned, Windows validates the window
        // handle, and every output is a live local for which zero is valid.
        unsafe {
            let mut rect: RECT = zeroed();
            if GetExitCodeProcess(process.as_raw_handle(), &mut status) == 0
                || status != STILL_ACTIVE as u32
                || IsWindowVisible(hwnd) == 0
                || GetAncestor(hwnd, GA_ROOT) != hwnd
                || hwnd == GetShellWindow()
                || GetWindowThreadProcessId(hwnd, &mut pid) == 0
                || pid != w.pid
                || GetWindowRect(hwnd, &mut rect) == 0
            {
                return Err(gone);
            }
            Ok(Shape {
                minimized: IsIconic(hwnd) != 0,
                rect: [rect.left, rect.top, rect.right, rect.bottom],
            })
        }
    }
    fn desktop(&self, stop: &Arc<AtomicBool>) -> Result<Observation> {
        let invalid = "Invalid primary desktop frame.";
        for bound in [1600, 1024, 640] {
            let frame = self.driver.native.invoke(
                "get_desktop_state",
                &json!({"max_image_dimension":bound}),
                stop,
            )?;
            if frame["isError"] == true {
                return Err(invalid);
            }
            let mut images = frame["content"]
                .as_array()
                .ok_or(invalid)?
                .iter()
                .filter(|i| i["type"] == "image");
            let image = images.next().ok_or(invalid)?;
            if images.next().is_some() {
                return Err(invalid);
            }
            let (mime, magic): (&'static str, &[u8]) = match image["mimeType"].as_str() {
                Some("image/png") => ("image/png", b"\x89PNG\r\n\x1a\n"),
                Some("image/jpeg") => ("image/jpeg", b"\xff\xd8\xff"),
                _ => return Err(invalid),
            };
            let data = image["data"].as_str().ok_or(invalid)?;
            if data.len() > 2_796_204 {
                continue;
            }
            let bytes = STANDARD.decode(data).map_err(|_| invalid)?;
            if bytes.len() > 2 * 1024 * 1024 {
                continue;
            }
            let dims = imagesize::blob_size(&bytes).map_err(|_| invalid)?;
            if !bytes.starts_with(magic)
                || dims.width == 0
                || dims.height == 0
                || dims.width.max(dims.height) > bound
            {
                return Err(invalid);
            }
            return Ok(Observation {
                snapshot: Uuid::new_v4().to_string(),
                size: (dims.width, dims.height),
                elements: Vec::new(),
                image: Some((mime, data.into())),
            });
        }
        Err(invalid)
    }
    /// Returns nothing if only the frame failed; the caller must then drop the
    /// helper and decide whether that is transient. Driver errors stay errors.
    fn window(
        &self,
        w: &Window,
        helper: &mut Option<capture::Helper>,
        fast: Option<&Binding>,
        compact: bool,
        stop: &Arc<AtomicBool>,
    ) -> Result<Option<Observation>> {
        let (tree, frame) = if let Some(bound) = fast {
            let tree = self.tree(w, stop)?;
            if tree.trusted
                && self.started(w)
                && self.binding().is_some_and(|now| now == *bound)
            {
                return Ok(Some(Observation {
                    snapshot: tree.snapshot,
                    size: (0, 0),
                    elements: tree.elements,
                    image: None,
                }));
            }
            let frame = capture::Helper::ensure(helper, w)?
                .begin(stop, compact)
                .and_then(|pending| pending.finish(stop));
            (tree, frame)
        } else {
            // Start this specific frame before reading accessibility, even
            // when the helper is already warm. Never prefetch the next one.
            let pending = capture::Helper::ensure(helper, w)?.begin(stop, compact)?;
            let tree = self.tree(w, stop)?;
            (tree, pending.finish(stop))
        };
        let Some(capture::Image { data, size }) = frame? else {
            return Ok(None);
        };
        Ok(Some(Observation {
            snapshot: tree.snapshot,
            size,
            elements: tree.elements,
            image: Some((if compact { "image/jpeg" } else { "image/png" }, data)),
        }))
    }
    fn tree(&self, w: &Window, stop: &Arc<AtomicBool>) -> Result<Tree> {
        let invalid = "Invalid selected window frame.";
        let mut snapshot = Uuid::new_v4().to_string();
        let mut elements = Vec::new();
        let mut trusted = false;
        if self.grant.control() {
            let id = decimal(&w.window_id)?;
            let frame=self.driver.native.invoke("get_window_state",&json!({"pid":w.pid,"window_id":id,"include_screenshot":false,"include_accessibility_tree":true,"max_image_dimension":0,"max_elements":200,"max_depth":12,"timeout_ms":1000,"tree_format":"elements"}),stop)?;
            let tree = &frame["structuredContent"];
            if frame["isError"] == true
                || !frame["content"]
                    .as_array()
                    .is_some_and(|c| c.iter().all(|i| i["type"] != "image"))
                || tree["pid"] != w.pid
                || tree["window_id"] != id
            {
                return Err(invalid);
            }
            snapshot = tree["snapshot_id"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 4096)
                .ok_or(invalid)?
                .into();
            if tree["degraded"] != true
                && let Some(items) = tree["elements"].as_array()
            {
                let prefix = format!("{snapshot}:");
                // The accessibility walk can stop on time or depth before
                // it reaches the element cap. Keep the image in those cases.
                trusted = tree["elements_complete"] == true
                    && tree["truncated"] == false
                    && items.len() < 200;
                for item in items.iter().take(200) {
                    let enabled = item["enabled"] == true;
                    let Some(token) = item["element_token"]
                        .as_str()
                        .filter(|s| s.starts_with(&prefix))
                    else {
                        trusted &= !enabled;
                        continue;
                    };
                    if enabled {
                        let label = short(&item["label"], 128);
                        // Rejects blank labels and icon-font glyphs.
                        trusted &= label.chars().any(char::is_alphanumeric);
                        elements.push(
                            json!({"token":token,"role":short(&item["role"],64),"label":label,"pointer":control_center(&item["frame"])}),
                        );
                    }
                }
                trusted &= !elements.is_empty();
            }
        }
        if stop.load(Ordering::Acquire) {
            return Err("Window selection ended.");
        }
        Ok(Tree {
            snapshot,
            elements,
            trusted,
        })
    }
}
// These screen coordinates are only used by the local click-through overlay.
fn control_center(frame: &Value) -> Option<[i32; 2]> {
    let axis = |position: &str, size: &str| {
        let origin = i32::try_from(frame[position].as_i64()?).ok()?;
        let span = i32::try_from(frame[size].as_u64()?).ok()?;
        (span > 0).then(|| origin.checked_add(span / 2)).flatten()
    };
    Some([axis("x", "w")?, axis("y", "h")?])
}

fn open_process(pid: u32) -> Result<OwnedHandle> {
    // SAFETY: OpenProcess has no preconditions; a non-null result is a new
    // handle whose sole owner is the returned value.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return Err("Selected window process is unavailable.");
        }
        Ok(OwnedHandle::from_raw_handle(process))
    }
}
fn foreground() -> usize {
    // SAFETY: GetForegroundWindow has no preconditions.
    unsafe { GetForegroundWindow() as usize }
}
/// Whether this desktop receives input, which it does not behind a secure desktop.
/// Unlike the foreground window, this is not briefly absent while minimizing.
fn input_desktop() -> bool {
    let mut point = POINT { x: 0, y: 0 };
    // SAFETY: The output is a live local. The call fails off the input desktop.
    unsafe { GetCursorPos(&mut point) != 0 }
}
/// The top-level window that ultimately owns `window`, such as a dialog's parent.
fn root_owner(window: usize) -> usize {
    // SAFETY: Windows validates the handle and returns null if it is invalid.
    unsafe { GetAncestor(window as HWND, GA_ROOTOWNER) as usize }
}
/// Tick of the latest input in this login session; carries no input content.
fn last_input() -> Option<u32> {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: The structure is live and its size is set.
    (unsafe { GetLastInputInfo(&mut info) } != 0).then_some(info.dwTime)
}
fn short(v: &Value, limit: usize) -> String {
    let mut units = 0;
    v.as_str()
        .unwrap_or_default()
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= limit
        })
        .collect()
}
impl Grant {
    fn control(&self) -> bool {
        matches!(
            match self {
                Self::Window(w) => &w.mode,
                Self::Desktop(d) => &d.mode,
            },
            Mode::Control
        )
    }
    fn background(&self) -> bool {
        matches!(self, Self::Window(w) if w.delivery == "background")
    }
    /// The selected window handle, or zero for the desktop.
    fn window_id(&self) -> usize {
        match self {
            Self::Window(w) => decimal(&w.window_id).map_or(0, |id| id as usize),
            Self::Desktop(_) => 0,
        }
    }
}
