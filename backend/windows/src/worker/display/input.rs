//! Foreground gestures for an authorized window or display layout.
//!
//! A single gesture includes its releases in one call. Timed sequences also
//! check focus and cancellation while Windows holds keys between calls.
pub(super) mod playback;
use super::super::{
    identity::{self, Identity},
    layout::{Layout, Rect, visible_window},
    protocol::{self, Result},
};
use serde_json::Value;
use std::time::Duration;
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const CONSENT: &str = "mira-computer-consent.exe";
/// Mouse buttons and modifiers that would change the meaning of a gesture while held.
const HELD: [i32; 10] = [1, 2, 4, 5, 6, 16, 17, 18, 91, 92];
const DRAG_STEPS: i32 = 32;
const WHEEL_TICK: i32 = 120;
/// Input is refused on a desktop with more visible top-level windows than this.
const MAX_WINDOWS: usize = 512;

enum Target {
    App(Identity),
    Shell,
    Unsafe,
}
fn classify(hwnd: HWND) -> Target {
    let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
    if root.is_null() {
        return Target::Unsafe;
    }
    if root == unsafe { GetShellWindow() } || root == unsafe { GetDesktopWindow() } {
        return Target::Shell;
    }
    let Ok(window) = identity::get(root) else {
        return Target::Unsafe;
    };
    let named = |name: &str| {
        window
            .exe
            .file_name()
            .is_none_or(|n| n.eq_ignore_ascii_case(name))
    };
    if named(CONSENT) || named("LockApp.exe") {
        Target::Unsafe
    } else {
        Target::App(window)
    }
}
fn root_at(p: POINT) -> usize {
    unsafe { GetAncestor(WindowFromPoint(p), GA_ROOT) as usize }
}
fn last_input() -> Option<u32> {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as _,
        dwTime: 0,
    };
    (unsafe { GetLastInputInfo(&mut info) } != 0).then_some(info.dwTime)
}
fn focused_control() -> Option<usize> {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as _,
        ..Default::default()
    };
    (unsafe { GetGUIThreadInfo(0, &mut info) } != 0 && !info.hwndFocus.is_null())
        .then_some(info.hwndFocus as usize)
}

/// Placement and owning thread of a visible top-level window. Holds no title or content.
#[derive(PartialEq)]
struct Top {
    hwnd: usize,
    pid: u32,
    thread: u32,
    area: [i32; 4],
}
impl Top {
    /// Skips hidden and cloaked windows, and overlays that never receive pointer input.
    fn read(hwnd: HWND) -> Option<Self> {
        const CLICK_THROUGH: u32 = WS_EX_LAYERED | WS_EX_TRANSPARENT;
        let (mut pid, mut cloaked, mut area) = (0, 0u32, RECT::default());
        let thread = unsafe {
            if IsWindowVisible(hwnd) == 0
                || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & CLICK_THROUGH
                    == CLICK_THROUGH
                || GetWindowRect(hwnd, &mut area) == 0
            {
                return None;
            }
            // A failed query leaves zero, which keeps the window in the comparison.
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED as _,
                (&raw mut cloaked).cast(),
                size_of::<u32>() as _,
            );
            GetWindowThreadProcessId(hwnd, &mut pid)
        };
        (thread != 0 && cloaked == 0).then_some(Self {
            hwnd: hwnd as usize,
            pid,
            thread,
            area: [area.left, area.top, area.right, area.bottom],
        })
    }
    fn covers(&self, p: POINT) -> bool {
        let [left, top, right, bottom] = self.area;
        (left..right).contains(&p.x) && (top..bottom).contains(&p.y)
    }
}
/// Visible top-level windows, topmost first.
struct Scene(Vec<Top>);
impl Scene {
    fn read(foreground: HWND) -> Option<Self> {
        unsafe extern "system" fn visit(hwnd: HWND, data: isize) -> i32 {
            let windows = unsafe { &mut *(data as *mut Vec<Top>) };
            windows.extend(Top::read(hwnd));
            i32::from(windows.len() <= MAX_WINDOWS)
        }
        let mut windows = Vec::<Top>::new();
        if unsafe { EnumWindows(Some(visit), (&raw mut windows) as isize) } == 0 {
            return None;
        }
        // Enumeration omits some shell surfaces, such as Start, which float above the rest.
        if !windows.iter().any(|w| w.hwnd == foreground as usize)
            && let Some(window) = Top::read(foreground)
        {
            windows.insert(0, window);
        }
        Some(Self(windows))
    }
    /// Windows covering a point, from the topmost down to and including the target.
    fn stack(&self, p: POINT, target: usize) -> Option<Vec<&Top>> {
        let mut stack = Vec::new();
        for window in self.0.iter().filter(|w| w.covers(p)) {
            stack.push(window);
            if window.hwnd == target {
                return Some(stack);
            }
        }
        None
    }
    /// Whether the target and everything over it at these points is still as captured.
    /// Changes below the target, or elsewhere on the desktop, do not matter.
    fn holds(&self, live: &Self, points: &[POINT], target: usize) -> bool {
        points.iter().all(|&p| {
            let captured = self.stack(p, target);
            captured.is_some() && captured == live.stack(p, target)
        })
    }
}

/// Operator activity, foreground and window placement that a captured frame depends on.
pub(super) struct Stamp {
    tick: u32,
    foreground: usize,
    control: Option<usize>,
    /// Absent while the shell, or nothing, is in the foreground.
    window: Option<Identity>,
    scene: Scene,
    scoped: Option<Rect>,
}
impl Stamp {
    /// Returns nothing while an elevated, consent or unidentifiable window has the foreground.
    pub(super) fn read() -> Option<Self> {
        let tick = last_input()?;
        let foreground = unsafe { GetForegroundWindow() };
        let window = if foreground.is_null() {
            None
        } else {
            match classify(foreground) {
                Target::App(window) => Some(window),
                Target::Shell => None,
                Target::Unsafe => return None,
            }
        };
        Some(Self {
            tick,
            foreground: foreground as usize,
            control: focused_control(),
            window,
            scene: Scene::read(foreground)?,
            scoped: None,
        })
    }
    pub(super) fn for_window(id: &Identity) -> Option<Self> {
        if unsafe { GetForegroundWindow() as usize } != id.hwnd {
            return None;
        }
        let mut stamp = Self::read()?;
        if !stamp.window.as_ref()?.same(id) {
            return None;
        }
        stamp.scoped = Some(visible_window(id.hwnd as HWND)?);
        Some(stamp)
    }
    pub(super) fn bounds(&self) -> Option<Rect> {
        self.scoped
    }
    pub(super) fn current(&self) -> bool {
        self.window.as_ref().is_none_or(Identity::current) && self.quiet()
    }
    /// The cheap part of `current`, repeated immediately before injection.
    fn quiet(&self) -> bool {
        let foreground = unsafe { GetForegroundWindow() } as usize;
        foreground == self.foreground
            && self
                .scoped
                .is_none_or(|r| visible_window(foreground as HWND) == Some(r))
            && !HELD.into_iter().any(|k| unsafe { GetAsyncKeyState(k) } < 0)
            && last_input() == Some(self.tick)
    }
    fn focused(&self) -> bool {
        self.window.is_some()
            && self.control.is_some_and(|control| {
                self.scoped.is_none()
                    || unsafe { GetAncestor(control as HWND, GA_ROOT) as usize }
                        == self.foreground
            })
            && self.control == focused_control()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Key {
    /// A physical button, after resolving the user's swapped-button setting.
    Mouse {
        right: bool,
    },
    Virtual {
        vk: VIRTUAL_KEY,
        extended: bool,
    },
    Unicode(u16),
}
#[derive(Clone, Copy)]
enum Event {
    Move(i32, i32),
    Relative(i32, i32),
    Wheel { delta: i32, horizontal: bool },
    Down(Key),
    Up(Key),
}
impl Event {
    fn native(self) -> INPUT {
        let mouse = |dx, dy, data: i32, flags| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx,
                    dy,
                    mouseData: data as _,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        let (key, up) = match self {
            Self::Relative(x, y) => {
                return mouse(x, y, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_MOVE_NOCOALESCE);
            }
            Self::Move(x, y) => {
                return mouse(
                    x,
                    y,
                    0,
                    MOUSEEVENTF_MOVE
                        | MOUSEEVENTF_ABSOLUTE
                        | MOUSEEVENTF_VIRTUALDESK
                        | MOUSEEVENTF_MOVE_NOCOALESCE,
                );
            }
            Self::Wheel { delta, horizontal } => {
                let flags = if horizontal {
                    MOUSEEVENTF_HWHEEL
                } else {
                    MOUSEEVENTF_WHEEL
                };
                return mouse(0, 0, delta, flags);
            }
            Self::Down(key) => (key, false),
            Self::Up(key) => (key, true),
        };
        let (vk, scan, flags) = match key {
            Key::Mouse { right } => {
                let flags = match (right, up) {
                    (false, false) => MOUSEEVENTF_LEFTDOWN,
                    (false, true) => MOUSEEVENTF_LEFTUP,
                    (true, false) => MOUSEEVENTF_RIGHTDOWN,
                    (true, true) => MOUSEEVENTF_RIGHTUP,
                };
                return mouse(0, 0, 0, flags);
            }
            Key::Virtual { vk, extended } => (
                vk,
                unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) } as u16,
                if extended { KEYEVENTF_EXTENDEDKEY } else { 0 },
            ),
            Key::Unicode(unit) => (0, unit, KEYEVENTF_UNICODE),
        };
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: scan,
                    dwFlags: flags | if up { KEYEVENTF_KEYUP } else { 0 },
                    ..Default::default()
                },
            },
        }
    }
}

enum Aim {
    /// Keyboard input goes to the control that was focused in the captured frame.
    Focus,
    /// Every injected pointer position must hit this top-level window, under the same
    /// overlaps as in the captured frame.
    Window { hwnd: usize, points: Vec<POINT> },
}
impl Aim {
    fn holds(&self, stamp: &Stamp) -> bool {
        match self {
            Self::Focus => stamp.focused(),
            Self::Window { hwnd, points } => {
                // A clipped cursor would land, and press, somewhere other than the target.
                let mut clip = RECT::default();
                *hwnd != 0
                    && (stamp.scoped.is_none() || *hwnd == stamp.foreground)
                    && unsafe { GetClipCursor(&mut clip) } != 0
                    && Scene::read(stamp.foreground as HWND)
                        .is_some_and(|live| stamp.scene.holds(&live, points, *hwnd))
                    && points.iter().all(|&p| {
                        (clip.left..clip.right).contains(&p.x)
                            && (clip.top..clip.bottom).contains(&p.y)
                            && root_at(p) == *hwnd
                    })
            }
        }
    }
}
struct Plan {
    events: Vec<Event>,
    aim: Aim,
    /// Original frame positions where a mouse button goes down or up.
    targets: Vec<(i32, i32)>,
}
fn tap(key: Key) -> [Event; 2] {
    [Event::Down(key), Event::Up(key)]
}
fn button(right: bool) -> Key {
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    Key::Mouse {
        right: right != swapped,
    }
}
fn motion(layout: &Layout, p: POINT) -> Event {
    let (x, y) = layout.absolute(p);
    Event::Move(x, y)
}
/// Returns the injected drag positions once every pixel between the endpoints is known to be
/// on a monitor and over the given window.
fn drag_path(layout: &Layout, from: POINT, to: POINT, hwnd: usize) -> Option<Vec<POINT>> {
    let span = (to.x - from.x).abs().max((to.y - from.y).abs());
    if span == 0 {
        return None;
    }
    let at = |i: i32| {
        let axis = |a: i32, b: i32| {
            a + (i64::from(b - a) * i64::from(i) / i64::from(span)) as i32
        };
        POINT {
            x: axis(from.x, to.x),
            y: axis(from.y, to.y),
        }
    };
    let visible = |p| layout.contains(p);
    if !(0..=span).map(at).all(|p| visible(p) && root_at(p) == hwnd) {
        return None;
    }
    let steps = span.min(DRAG_STEPS);
    Some((0..=steps).map(|k| at(span * k / steps)).collect())
}
fn plan(
    method: &str,
    args: &Value,
    stamp: &Stamp,
    layout: &Layout,
    frame: (i32, i32),
) -> Result<Option<Plan>> {
    let point = |x: &str, y: &str| {
        let axis = |k: &str| args[k].as_i64().and_then(|v| i32::try_from(v).ok());
        let pixel = (axis(x)?, axis(y)?);
        if let Some(area) = stamp.scoped {
            let p = area.map_pixel(pixel, frame)?;
            return layout
                .contains(p)
                .then_some(((p.x - area.x, p.y - area.y), p));
        }
        Some((pixel, layout.map(pixel, frame)?))
    };
    let foreground = stamp.window.as_ref().map(|w| w.hwnd);
    let plan = match method {
        "move" | "click" | "right_click" | "double_click" => {
            protocol::keys(args, &["x", "y"])?;
            let Some((pixel, p)) = point("x", "y") else {
                return Ok(None);
            };
            let Target::App(window) = classify(unsafe { WindowFromPoint(p) }) else {
                return Ok(None);
            };
            let mut events = vec![motion(layout, p)];
            let presses = match method {
                "move" => 0,
                "double_click" => 2,
                _ => 1,
            };
            let key = button(method == "right_click");
            for _ in 0..presses {
                events.extend(tap(key));
            }
            Plan {
                events,
                targets: if presses > 0 { vec![pixel] } else { vec![] },
                aim: Aim::Window {
                    hwnd: window.hwnd,
                    points: vec![p],
                },
            }
        }
        "drag" => {
            protocol::keys(args, &["x", "y", "toX", "toY"])?;
            let (Some((start, from)), Some((end, to)), Some(hwnd)) =
                (point("x", "y"), point("toX", "toY"), foreground)
            else {
                return Ok(None);
            };
            let Some(points) = drag_path(layout, from, to, hwnd) else {
                return Ok(None);
            };
            let key = button(false);
            let mut events = vec![motion(layout, from), Event::Down(key)];
            events.extend(points.iter().skip(1).map(|&p| motion(layout, p)));
            events.push(Event::Up(key));
            Plan {
                events,
                targets: vec![start, end],
                aim: Aim::Window { hwnd, points },
            }
        }
        "scroll" => {
            protocol::keys(args, &["x", "y", "direction", "ticks"])?;
            let (delta, horizontal) = match args["direction"].as_str() {
                Some("up") => (WHEEL_TICK, false),
                Some("down") => (-WHEEL_TICK, false),
                Some("right") => (WHEEL_TICK, true),
                Some("left") => (-WHEEL_TICK, true),
                _ => return Ok(None),
            };
            let ticks = args["ticks"].as_u64().filter(|n| (1..=8).contains(n));
            // Windows routes the wheel to the hovered or the focused window depending on a
            // user setting, so both must be the same one. `Aim` checks the hovered window.
            let (Some((_, p)), Some(ticks), Some(hwnd)) =
                (point("x", "y"), ticks, foreground)
            else {
                return Ok(None);
            };
            let mut events = vec![motion(layout, p)];
            events.extend((0..ticks).map(|_| Event::Wheel { delta, horizontal }));
            Plan {
                events,
                targets: vec![],
                aim: Aim::Window {
                    hwnd,
                    points: vec![p],
                },
            }
        }
        "press" => {
            protocol::keys(args, &["key"])?;
            let name = args["key"].as_str().unwrap_or_default();
            let (vk, extended) = match name {
                "enter" => (VK_RETURN, false),
                "tab" | "shift_tab" => (VK_TAB, false),
                "escape" => (VK_ESCAPE, false),
                "space" => (VK_SPACE, false),
                "backspace" => (VK_BACK, false),
                "delete" => (VK_DELETE, true),
                "home" => (VK_HOME, true),
                "end" => (VK_END, true),
                "page_up" => (VK_PRIOR, true),
                "page_down" => (VK_NEXT, true),
                "left" => (VK_LEFT, true),
                "right" => (VK_RIGHT, true),
                "up" => (VK_UP, true),
                "down" => (VK_DOWN, true),
                _ => return Ok(None),
            };
            let mut events = tap(Key::Virtual { vk, extended }).to_vec();
            if name == "shift_tab" {
                let [down, up] = tap(Key::Virtual {
                    vk: VK_SHIFT,
                    extended: false,
                });
                events.insert(0, down);
                events.push(up);
            }
            Plan {
                events,
                targets: vec![],
                aim: Aim::Focus,
            }
        }
        "type" => {
            protocol::keys(args, &["text"])?;
            let Some(text) = args["text"]
                .as_str()
                .filter(|s| !s.is_empty() && s.encode_utf16().count() <= 4096)
            else {
                return Ok(None);
            };
            Plan {
                events: text
                    .encode_utf16()
                    .flat_map(|unit| tap(Key::Unicode(unit)))
                    .collect(),
                targets: vec![],
                aim: Aim::Focus,
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(plan))
}

fn inject(batch: &[INPUT]) -> usize {
    let sent =
        unsafe { SendInput(batch.len() as _, batch.as_ptr(), size_of::<INPUT>() as _) };
    (sent as usize).min(batch.len())
}
/// Releases whatever an interrupted batch left down. Returns false if Windows refused.
fn release(sent: &[Event]) -> bool {
    let mut held = Vec::new();
    for event in sent {
        match *event {
            Event::Down(key) => held.push(key),
            Event::Up(key) => held.retain(|h| *h != key),
            Event::Move(..) | Event::Relative(..) | Event::Wheel { .. } => {}
        }
    }
    let mut batch: Vec<_> = held
        .into_iter()
        .rev()
        .map(|key| Event::Up(key).native())
        .collect();
    for _ in 0..5 {
        if batch.is_empty() {
            return true;
        }
        let released = inject(&batch);
        batch.drain(..released);
        if !batch.is_empty() {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    batch.is_empty()
}

pub(super) enum Effect {
    Refused,
    Partial {
        released: bool,
    },
    /// Windows accepted the whole batch, which does not prove that the target acted on it.
    Unverified,
}
impl Effect {
    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::Refused => "refused",
            Self::Partial { .. } => "partial",
            Self::Unverified => "unverified",
        }
    }
}
/// Plans one gesture, runs `authorize`, then injects only if nothing changed since `stamp`.
pub(super) fn perform(
    method: &str,
    args: &Value,
    stamp: &Stamp,
    layout: &Layout,
    frame: (i32, i32),
    authorize: impl FnOnce(&[(i32, i32)]) -> Result<bool>,
) -> Result<Effect> {
    if !stamp.current() {
        return Ok(Effect::Refused);
    }
    let Some(Plan {
        events,
        aim,
        targets,
    }) = plan(method, args, stamp, layout, frame)?
    else {
        return Ok(Effect::Refused);
    };
    dispatch(&events, &aim, stamp, || authorize(&targets), || true, None)
}

fn dispatch(
    events: &[Event],
    aim: &Aim,
    stamp: &Stamp,
    authorize: impl FnOnce() -> Result<bool>,
    active: impl FnOnce() -> bool,
    tick: Option<&mut u32>,
) -> Result<Effect> {
    let mut batch: Vec<_> = events.iter().map(|e| e.native()).collect();
    if !authorize()? {
        return Ok(Effect::Refused);
    }
    // Slowest check first, so operator activity is read last before injection.
    if !(stamp.current() && aim.holds(stamp) && active() && stamp.quiet()) {
        return Ok(Effect::Refused);
    }
    if let Some(tick) = tick {
        *tick = playback::timestamp(&mut batch);
    }
    let sent = inject(&batch);
    Ok(if sent == 0 {
        Effect::Refused
    } else if sent < batch.len() {
        Effect::Partial {
            released: release(&events[..sent]),
        }
    } else {
        Effect::Unverified
    })
}
