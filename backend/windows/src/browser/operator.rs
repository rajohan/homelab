//! Input for a visible, human-controlled website tab. Commands are confined to this renderer.
use super::page::{Page, Result, devtools};
use homelab_browser::{
    page::{mouse_button, virtual_key},
    wire::viewer::{Button, Coord, Input, Key, Modifier},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use uuid::Uuid;
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2;

fn modifiers(flags: &Option<Vec<Modifier>>) -> u8 {
    flags.iter().flatten().fold(0, |mask, f| {
        mask | match f {
            Modifier::Alt => 1,
            Modifier::Ctrl => 2,
            Modifier::Super => 4,
            Modifier::Shift => 8,
        }
    })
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
        let (x_ratio, y_ratio) = page.frame_ratios(size)?;
        Ok(Self {
            width: size.0,
            height: size.1,
            x_ratio,
            y_ratio,
            scale,
            mobile,
        })
    }
    fn css_point(self, x: Coord, y: Coord) -> Result<(f64, f64)> {
        let (x, y) = (x.0 as u32, y.0 as u32);
        if x >= self.width || y >= self.height {
            return Err("Point outside current frame".into());
        }
        Ok((f64::from(x) * self.x_ratio, f64::from(y) * self.y_ratio))
    }
    fn point(self, x: Coord, y: Coord) -> Result<(f64, f64)> {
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
        let (name, mask) = button.map_or(("none", 0), mouse_button);
        devtools(
            core,
            "Input.dispatchMouseEvent",
            json!({"type":kind,"x":x,"y":y,"button":name,"buttons":if down{mask}else{0},"clickCount":count,"modifiers":flags}),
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
        let input = Input::deserialize(data)?;
        if !input.valid() {
            return Err("Invalid modifiers".into());
        }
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
            Input::TypeText { text } => {
                devtools(core, "Input.insertText", json!({"text":text}))?;
            }
            Input::Key {
                key,
                modifiers: flags,
            } => key_event(core, &key, modifiers(&flags))?,
            Input::PointerCancel(ref p) => {
                if self.press.as_ref().is_some_and(|v| v.id == p.gesture_id) {
                    self.cancel()?;
                }
            }
            Input::PointerMove(ref p) | Input::PointerUp { point: ref p, .. } => {
                if let Some(press) = self.press.as_mut().filter(|v| v.id == p.gesture_id)
                {
                    let pixel = press.geometry.point(p.x, p.y)?;
                    let count = match input {
                        Input::PointerUp {
                            button,
                            click_count,
                            ..
                        } => {
                            if button != press.button {
                                return Err("Pointer gesture changed".into());
                            }
                            click_count.0 as u8
                        }
                        _ => 0,
                    };
                    let up = count != 0;
                    press.deadline = Instant::now() + Duration::from_secs(120);
                    mouse(
                        core,
                        if up { "mouseReleased" } else { "mouseMoved" },
                        pixel,
                        Some(press.button),
                        count,
                        modifiers(&p.modifiers),
                        press.geometry.mobile,
                    )?;
                    if up {
                        self.press = None;
                    }
                }
            }
            Input::Move { .. } if self.press.is_some() || display.1 => {
                return Ok(json!({"effect":"unverified","cursor":"default"}));
            }
            action => {
                let g = Geometry::new(page, frame, display.0, display.1)?;
                valid()?;
                match action {
                    Input::Move { x, y } => {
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
                    Input::PointerDown {
                        point: p,
                        button,
                        click_count,
                    } => {
                        if self.press.as_ref().is_some_and(|v| v.id == p.gesture_id) {
                            return Ok(receipt);
                        }
                        let point = g.point(p.x, p.y)?;
                        let flags = modifiers(&p.modifiers);
                        self.cancel()?;
                        valid()?;
                        self.press = Some(Press {
                            core: core.clone(),
                            tab: page.id,
                            doc,
                            epoch,
                            id: p.gesture_id,
                            button,
                            geometry: g,
                            deadline: Instant::now() + Duration::from_secs(120),
                        });
                        mouse(
                            core,
                            "mousePressed",
                            point,
                            Some(button),
                            click_count.0 as u8,
                            flags,
                            g.mobile,
                        )?;
                    }
                    Input::Scroll {
                        x,
                        y,
                        delta_x,
                        delta_y,
                    } => {
                        let (x, y) = g.point(x, y)?;
                        devtools(
                            core,
                            "Input.dispatchMouseEvent",
                            json!({"type":"mouseWheel","x":x,"y":y,"deltaX":delta_x,"deltaY":delta_y}),
                        )?;
                    }
                    Input::ClickAt {
                        x,
                        y,
                        button,
                        count,
                    } => {
                        let count = count.map_or(1, |n| n.0 as u8);
                        let button = button.unwrap_or(Button::Left);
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
                    Input::Drag { x, y, to_x, to_y } => {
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
fn key_event(core: &ICoreWebView2, key: &Key, flags: u8) -> Result<()> {
    let (name, code) = virtual_key(key)?;
    let key = name.as_str();
    if flags & 6 != 0 && matches!(key, "c" | "v" | "x") {
        return Err("Use browser clipboard controls".into());
    }
    let text = match (key, flags) {
        ("Enter", 0) => "\r",
        (" ", 0) => " ",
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
