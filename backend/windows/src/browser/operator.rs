//! Input for a visible, human-controlled website tab. Commands are confined to this renderer.
use super::page::{Page, Result, devtools};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use uuid::Uuid;
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2;

#[derive(Clone, Copy, Deserialize, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Button {
    #[default]
    Left,
    Middle,
    Right,
}
impl Button {
    fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Middle => "middle",
            Self::Right => "right",
        }
    }
    fn mask(self) -> u8 {
        match self {
            Self::Left => 1,
            Self::Right => 2,
            Self::Middle => 4,
        }
    }
}
fn one() -> u8 {
    1
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Modifier {
    Alt,
    Ctrl,
    Super,
    Shift,
}
fn modifiers(flags: &[Modifier]) -> Result<u8> {
    if flags.len() > 4 {
        return Err("Invalid modifiers".into());
    }
    Ok(flags.iter().fold(0, |mask, f| {
        mask | match f {
            Modifier::Alt => 1,
            Modifier::Ctrl => 2,
            Modifier::Super => 4,
            Modifier::Shift => 8,
        }
    }))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Pointer {
    gesture_id: Uuid,
    x: u32,
    y: u32,
    #[serde(default)]
    modifiers: Vec<Modifier>,
    #[serde(default)]
    button: Button,
    #[serde(default = "one")]
    click_count: u8,
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Event {
    Move {
        x: u32,
        y: u32,
    },
    Scroll {
        x: u32,
        y: u32,
        #[serde(rename = "deltaX")]
        delta_x: i32,
        #[serde(rename = "deltaY")]
        delta_y: i32,
    },
    ClickAt {
        x: u32,
        y: u32,
        #[serde(default)]
        button: Button,
        #[serde(default = "one")]
        count: u8,
    },
    Drag {
        x: u32,
        y: u32,
        #[serde(rename = "toX")]
        to_x: u32,
        #[serde(rename = "toY")]
        to_y: u32,
    },
    TypeText {
        text: String,
    },
    Key {
        key: String,
        #[serde(default)]
        modifiers: Vec<Modifier>,
    },
    PointerDown(Pointer),
    PointerMove(Pointer),
    PointerUp(Pointer),
    PointerCancel(Pointer),
}
#[derive(Clone, Copy)]
struct Geometry {
    width: u32,
    height: u32,
    x_ratio: f64,
    y_ratio: f64,
    scale: f64,
    mobile: bool,
}
impl Geometry {
    fn new(page: &Page, size: (u32, u32), scale: f64, mobile: bool) -> Result<Self> {
        let metrics = devtools(&page.view.core, "Page.getLayoutMetrics", json!({}))?;
        let ratio = |axis: &str, pixels: u32| -> Result<f64> {
            let css = metrics["cssVisualViewport"][axis]
                .as_f64()
                .filter(|n| n.is_finite() && *n > 0.)
                .ok_or("No rendered viewport")?;
            if pixels == 0 {
                return Err("No displayed frame".into());
            }
            Ok(css / f64::from(pixels))
        };
        Ok(Self {
            width: size.0,
            height: size.1,
            x_ratio: ratio("clientWidth", size.0)?,
            y_ratio: ratio("clientHeight", size.1)?,
            scale,
            mobile,
        })
    }
    fn css_point(self, x: u32, y: u32) -> Result<(f64, f64)> {
        if x >= self.width || y >= self.height {
            return Err("Point outside current frame".into());
        }
        Ok((f64::from(x) * self.x_ratio, f64::from(y) * self.y_ratio))
    }
    fn point(self, x: u32, y: u32) -> Result<(f64, f64)> {
        Ok(self.input_point(self.css_point(x, y)?))
    }
    fn input_point(self, (x, y): (f64, f64)) -> (f64, f64) {
        (x * self.scale, y * self.scale)
    }
}
fn mouse(
    core: &ICoreWebView2,
    kind: &str,
    point: (f64, f64),
    button: Option<Button>,
    count: u8,
    flags: u8,
    mobile: bool,
) -> Result<()> {
    let (x, y) = point;
    let down = kind != "mouseReleased";
    if mobile && button == Some(Button::Left) {
        let phase = match kind {
            "mousePressed" => "touchStart",
            "mouseMoved" => "touchMove",
            _ if x < 0. => "touchCancel",
            _ => "touchEnd",
        };
        let points = if down {
            json!([{"x":x,"y":y,"id":1,"radiusX":1,"radiusY":1,"force":1}])
        } else {
            json!([])
        };
        devtools(
            core,
            "Input.dispatchTouchEvent",
            json!({"type":phase,"touchPoints":points,"modifiers":flags}),
        )?;
    } else if !mobile || button.is_some() {
        devtools(
            core,
            "Input.dispatchMouseEvent",
            json!({"type":kind,"x":x,"y":y,"button":button.map_or("none",Button::name),"buttons":if down{button.map_or(0,Button::mask)}else{0},"clickCount":count,"modifiers":flags}),
        )?;
    }
    Ok(())
}
struct Press {
    core: ICoreWebView2,
    tab: Uuid,
    doc: Uuid,
    epoch: Uuid,
    id: Uuid,
    button: Button,
    geometry: Geometry,
    deadline: Instant,
}
#[derive(Default)]
pub struct Operator {
    press: Option<Press>,
}
impl Operator {
    pub fn cancel(&mut self) -> Result<()> {
        if let Some(p) = self.press.take() {
            mouse(
                &p.core,
                "mouseReleased",
                (-1., -1.),
                Some(p.button),
                0,
                0,
                p.geometry.mobile,
            )?;
        }
        Ok(())
    }
    pub fn revalidate(&mut self, scope: Option<(Uuid, Uuid, Uuid)>) -> Result<()> {
        if self.press.as_ref().is_some_and(|p| {
            scope != Some((p.tab, p.doc, p.epoch)) || Instant::now() >= p.deadline
        }) {
            self.cancel()?;
        }
        Ok(())
    }
    pub fn input(
        &mut self,
        page: &Page,
        data: &Value,
        frame: (u32, u32),
        display: (f64, bool),
        epoch: Uuid,
        current: impl Fn() -> bool,
    ) -> Result<Value> {
        let input: Event = serde_json::from_value(data.clone())?;
        let doc = page.document.get();
        let core = &page.view.core;
        self.revalidate(Some((page.id, doc, epoch)))?;
        let valid = || -> Result<()> {
            if !current() || page.document.get() != doc {
                Err("Operator presentation changed".into())
            } else {
                Ok(())
            }
        };
        valid()?;
        let receipt = json!({"effect":"unverified"});
        match input {
            Event::TypeText { text } => {
                if text.is_empty()
                    || text.contains('\0')
                    || text.encode_utf16().count() > 4000
                {
                    return Err("Invalid typed text".into());
                }
                devtools(core, "Input.insertText", json!({"text":text}))?;
            }
            Event::Key {
                key,
                modifiers: flags,
            } => key_event(core, &key, modifiers(&flags)?)?,
            Event::PointerCancel(ref p) => {
                if self.press.as_ref().is_some_and(|v| v.id == p.gesture_id) {
                    self.cancel()?;
                }
            }
            Event::PointerMove(ref p) | Event::PointerUp(ref p) => {
                let up = matches!(input, Event::PointerUp(_));
                if let Some(press) = self.press.as_mut().filter(|v| v.id == p.gesture_id)
                {
                    let pixel = press.geometry.point(p.x, p.y)?;
                    if up
                        && (p.button != press.button || !(1..=3).contains(&p.click_count))
                    {
                        return Err("Pointer gesture changed".into());
                    }
                    press.deadline = Instant::now() + Duration::from_secs(120);
                    mouse(
                        core,
                        if up { "mouseReleased" } else { "mouseMoved" },
                        pixel,
                        Some(press.button),
                        if up { p.click_count } else { 0 },
                        modifiers(&p.modifiers)?,
                        press.geometry.mobile,
                    )?;
                    if up {
                        self.press = None;
                    }
                }
            }
            Event::Move { .. } if self.press.is_some() || display.1 => {
                return Ok(json!({"effect":"unverified","cursor":"default"}));
            }
            action => {
                let g = Geometry::new(page, frame, display.0, display.1)?;
                valid()?;
                match action {
                    Event::Move { x, y } => {
                        let css = g.css_point(x, y)?;
                        mouse(
                            core,
                            "mouseMoved",
                            g.input_point(css),
                            None,
                            0,
                            0,
                            g.mobile,
                        )?;
                        valid()?;
                        let cursor = super::context::cursor(page, css);
                        valid()?;
                        return Ok(json!({"effect":"unverified","cursor":cursor}));
                    }
                    Event::PointerDown(p) => {
                        if self.press.as_ref().is_some_and(|v| v.id == p.gesture_id) {
                            return Ok(receipt);
                        }
                        if !(1..=3).contains(&p.click_count) {
                            return Err("Invalid click count".into());
                        }
                        let point = g.point(p.x, p.y)?;
                        let flags = modifiers(&p.modifiers)?;
                        self.cancel()?;
                        valid()?;
                        self.press = Some(Press {
                            core: core.clone(),
                            tab: page.id,
                            doc,
                            epoch,
                            id: p.gesture_id,
                            button: p.button,
                            geometry: g,
                            deadline: Instant::now() + Duration::from_secs(120),
                        });
                        mouse(
                            core,
                            "mousePressed",
                            point,
                            Some(p.button),
                            p.click_count,
                            flags,
                            g.mobile,
                        )?;
                    }
                    Event::Scroll {
                        x,
                        y,
                        delta_x,
                        delta_y,
                    } => {
                        if !(-2400..=2400).contains(&delta_x)
                            || !(-2400..=2400).contains(&delta_y)
                        {
                            return Err("Invalid scroll distance".into());
                        }
                        let (x, y) = g.point(x, y)?;
                        devtools(
                            core,
                            "Input.dispatchMouseEvent",
                            json!({"type":"mouseWheel","x":x,"y":y,"deltaX":delta_x,"deltaY":delta_y}),
                        )?;
                    }
                    Event::ClickAt {
                        x,
                        y,
                        button,
                        count,
                    } => {
                        if !(1..=2).contains(&count) {
                            return Err("Invalid click count".into());
                        }
                        let point = g.point(x, y)?;
                        self.cancel()?;
                        valid()?;
                        mouse(
                            core,
                            "mousePressed",
                            point,
                            Some(button),
                            count,
                            0,
                            g.mobile,
                        )?;
                        if valid().is_err() {
                            mouse(
                                core,
                                "mouseReleased",
                                (-1., -1.),
                                Some(button),
                                0,
                                0,
                                g.mobile,
                            )?;
                            return Err("Operator presentation changed".into());
                        }
                        mouse(
                            core,
                            "mouseReleased",
                            point,
                            Some(button),
                            count,
                            0,
                            g.mobile,
                        )?;
                    }
                    Event::Drag { x, y, to_x, to_y } => {
                        let from = g.point(x, y)?;
                        let to = g.point(to_x, to_y)?;
                        let left = Some(Button::Left);
                        self.cancel()?;
                        valid()?;
                        mouse(core, "mousePressed", from, left, 1, 0, g.mobile)?;
                        let moved = valid()
                            .and_then(|_| {
                                mouse(core, "mouseMoved", to, left, 0, 0, g.mobile)
                            })
                            .and_then(|_| valid());
                        mouse(
                            core,
                            "mouseReleased",
                            if moved.is_ok() { to } else { (-1., -1.) },
                            left,
                            0,
                            0,
                            g.mobile,
                        )?;
                        moved?;
                    }
                    _ => return Err("Invalid pointer action".into()),
                }
            }
        }
        Ok(receipt)
    }
}
fn key_event(core: &ICoreWebView2, key: &str, flags: u8) -> Result<()> {
    let (code, name) = match key {
        "BackSpace" => (8, "Backspace"),
        "Tab" => (9, "Tab"),
        "Return" => (13, "Enter"),
        "Escape" => (27, "Escape"),
        "space" => (32, " "),
        "Page_Up" => (33, "PageUp"),
        "Page_Down" => (34, "PageDown"),
        "End" => (35, "End"),
        "Home" => (36, "Home"),
        "Left" => (37, "ArrowLeft"),
        "Up" => (38, "ArrowUp"),
        "Right" => (39, "ArrowRight"),
        "Down" => (40, "ArrowDown"),
        "Delete" => (46, "Delete"),
        s if s.len() == 1 && s.as_bytes()[0].is_ascii_lowercase()
            || s.len() == 1 && s.as_bytes()[0].is_ascii_digit() =>
        {
            (i32::from(s.as_bytes()[0].to_ascii_uppercase()), s)
        }
        s => {
            let num = s
                .strip_prefix('F')
                .and_then(|s| s.parse::<u8>().ok())
                .filter(|n| (1..=12).contains(n))
                .ok_or("Invalid key")?;
            if s != format!("F{num}") {
                return Err("Invalid key".into());
            }
            (111 + i32::from(num), s)
        }
    };
    if flags & 6 != 0 && matches!(key, "c" | "v" | "x") {
        return Err("Use browser clipboard controls".into());
    }
    let text = match (key, flags) {
        ("Return", 0) => "\r",
        ("space", 0) => " ",
        _ => "",
    };
    devtools(
        core,
        "Input.dispatchKeyEvent",
        json!({"type":if text.is_empty(){"rawKeyDown"}else{"keyDown"},"key":name,"windowsVirtualKeyCode":code,"modifiers":flags,"text":text}),
    )?;
    devtools(
        core,
        "Input.dispatchKeyEvent",
        json!({"type":"keyUp","key":name,"windowsVirtualKeyCode":code,"modifiers":flags}),
    )?;
    Ok(())
}
