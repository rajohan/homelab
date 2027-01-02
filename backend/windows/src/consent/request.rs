use crate::{
    browser::{DesktopSession, ready_desktop},
    worker::{
        identity::{self, Identity},
        layout::Layout,
        protocol::Result,
    },
};
#[path = "deadlines.rs"]
mod deadlines;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};
use uuid::Uuid;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Incoming {
    chat_computer: Option<uuid::Uuid>,
    id: String,
    run_id: String,
    origin: String,
    mode: String,
    consent_expires_at: String,
    expires_at: String,
    keep_open: bool,
    scope: String,
}
pub(super) struct State {
    pub chat_computer: Option<uuid::Uuid>,
    pub origin: String,
    pub control: bool,
    pub whole: bool,
    pub displays: bool,
    pub keep_open: bool,
    pub windows: Vec<Identity>,
    // Only the opaque ID and a short display label leave this process.
    choices: Vec<(Uuid, Identity)>,
    choices_until: Instant,
    pub destroyed: HashSet<usize>,
    pub selected: Option<usize>,
    pub active: bool,
    pub consent_deadline: Instant,
    pub session_deadline: Instant,
    pub layout: Layout,
    pub background: bool,
    desktop: DesktopSession,
}
fn window_target(w: &Identity, background: bool) -> Value {
    json!({"executable":w.exe,"pid":w.pid,"windowId":w.hwnd.to_string(),"startedAt":w.started.to_string(),"delivery":if background{"background"}else{"foreground"}})
}
impl State {
    pub fn parse(v: Value) -> Result<Self> {
        let input: Incoming = serde_json::from_value(v)?;
        for id in [&input.id, &input.run_id] {
            if id.len() != 36
                || uuid::Uuid::parse_str(id)?.hyphenated().to_string()
                    != id.to_ascii_lowercase()
            {
                return Err("Invalid consent identity".into());
            }
        }
        if !input.origin.is_ascii()
            || input.origin.len() > 512
            || input.origin.chars().any(char::is_control)
        {
            return Err("Invalid consent origin".into());
        }
        let u = url::Url::parse(&input.origin)?;
        if u.scheme() != "https"
            || !u.username().is_empty()
            || u.password().is_some()
            || u.path() != "/"
            || u.query().is_some()
            || u.fragment().is_some()
            || u.origin().ascii_serialization() != input.origin
        {
            return Err("Canonical private HTTPS origin required".into());
        }
        if !matches!(&*input.mode, "view" | "control")
            || !matches!(&*input.scope, "window" | "desktop" | "displays")
        {
            return Err("Invalid consent scope".into());
        }
        if let Some(computer) = input.chat_computer
            && (input.mode != "control"
                || input.scope != "displays"
                || input.keep_open
                || input.origin != "https://computer.home.rajohan.no"
                || !crate::installation::chat_computer(computer))
        {
            return Err("This pairing is not enabled for direct chat.".into());
        }
        let deadlines = deadlines::verify(
            &input.consent_expires_at,
            &input.expires_at,
            input.keep_open,
            input.chat_computer.is_some(),
        )?;
        let desktop = ready_desktop()?;
        let layout = Layout::current()?;
        Ok(Self {
            chat_computer: input.chat_computer,
            origin: input.origin,
            control: input.mode == "control",
            whole: input.scope != "window",
            displays: input.scope == "displays",
            keep_open: input.keep_open,
            consent_deadline: deadlines.selection,
            session_deadline: deadlines.session,
            windows: vec![],
            choices: vec![],
            choices_until: Instant::now(),
            destroyed: HashSet::new(),
            selected: None,
            background: false,
            active: false,
            desktop,
            layout,
        })
    }
    pub fn inventory(&mut self) -> Result<()> {
        if !self.whole {
            self.windows = identity::inventory()?
        }
        Ok(())
    }
    pub fn check(&self) -> Result<()> {
        let now = Instant::now();
        if now >= self.session_deadline
            || (!self.active && now >= self.consent_deadline)
            || ready_desktop()? != self.desktop
            || self
                .chat_computer
                .is_some_and(|id| !crate::installation::chat_computer(id))
        {
            return Err("Local desktop changed or expired".into());
        }
        if self.whole {
            let current = Layout::current()?;
            if self.layout.primary != current.primary
                || (self.displays && self.layout.id != current.id)
            {
                return Err("Display layout changed".into());
            }
        }
        if let Some(i) = self.selected
            && (self.destroyed.contains(&self.windows[i].hwnd)
                || !self.windows[i].current())
        {
            return Err("Selected window changed".into());
        }
        Ok(())
    }
    pub fn destroyed(&mut self, hwnd: usize) -> bool {
        self.choices.retain(|(_, w)| w.hwnd != hwnd);
        if self.windows.iter().any(|w| w.hwnd == hwnd) {
            self.destroyed.insert(hwnd);
        }
        self.selected.is_some_and(|i| self.windows[i].hwnd == hwnd)
    }
    pub fn select(&mut self, action: &str) -> Result<Option<Value>> {
        let parts: Vec<_> = action.split(':').collect();
        let ["allow", pick, answer] = parts.as_slice() else {
            return Ok(None);
        };
        let background = *answer == "background";
        if self.active
            || self.chat_computer.is_some()
            || !matches!(*answer, "yes" | "no" | "background")
            || background && (self.whole || !self.control)
            || self.control && !self.displays && *answer == "no"
        {
            return Ok(None);
        }
        self.check()?;
        let target = if self.whole {
            if *pick != "screen" {
                return Ok(None);
            }
            if self.displays {
                json!({"scope":"displays","layout":self.layout.id,"delivery":"foreground"})
            } else {
                json!({"scope":"desktop","displayId":"primary","delivery":"foreground"})
            }
        } else {
            let Some(i) = pick
                .parse::<usize>()
                .ok()
                .filter(|i| i.to_string() == *pick && *i < self.windows.len())
            else {
                return Ok(None);
            };
            let w = &self.windows[i];
            if self.destroyed.contains(&w.hwnd) || !w.current() {
                return Err("Selected window changed".into());
            }
            self.selected = Some(i);
            self.background = background;
            window_target(w, background)
        };
        self.active = true;
        Ok(Some(target))
    }
    pub fn start_chat(&mut self) -> Result<Value> {
        if self.active || self.chat_computer.is_none() {
            return Err("No PC selected for chat.".into());
        }
        self.check()?;
        self.active = true;
        Ok(json!({"scope":"displays","layout":self.layout.id,"delivery":"foreground"}))
    }
    fn pin(&mut self, w: Identity, foreground: bool) -> Result<Value> {
        if foreground && crate::worker::layout::visible_window(w.hwnd as _).is_none() {
            return Ok(json!({"unavailable":"window"}));
        }
        self.windows = vec![w];
        self.selected = Some(0);
        self.background = !foreground;
        self.check()?;
        Ok(window_target(&self.windows[0], self.background))
    }
    pub fn chat_target(&mut self, params: &Value) -> Result<Value> {
        use crate::worker::protocol::keys;
        if self.chat_computer.is_none() || !self.active {
            return Err("No PC selected for chat.".into());
        }
        match params["kind"].as_str() {
            Some("windows") => {
                keys(params, &["kind"])?;
                self.choices = identity::inventory()?
                    .into_iter()
                    .take(64)
                    .map(|window| (Uuid::new_v4(), window))
                    .collect();
                self.choices_until = Instant::now() + Duration::from_secs(60);
                let front = unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow()
                } as usize;
                let windows: Vec<_> = self
                    .choices
                    .iter()
                    .map(|(id, w)| {
                        let name =
                            w.exe.file_name().unwrap_or_default().to_string_lossy();
                        let prefix = if w.hwnd == front { "[Foreground] " } else { "" };
                        let label: String =
                            format!("{prefix}{name} · {}", w.title.trim())
                                .chars()
                                .filter(|c| !c.is_control())
                                .take(64)
                                .collect();
                        json!({"id":id,"label":label})
                    })
                    .collect();
                self.check()?;
                Ok(json!({"windows":windows}))
            }
            Some("window" | "foreground") => {
                keys(params, &["kind", "id"])?;
                let id: Uuid = serde_json::from_value(params["id"].clone())?;
                if Instant::now() >= self.choices_until {
                    self.choices.clear();
                }
                let Some((_, w)) = self
                    .choices
                    .iter()
                    .find(|(token, w)| *token == id && w.current())
                else {
                    return Ok(json!({"unavailable":"window"}));
                };
                self.pin(w.clone(), params["kind"] == "foreground")
            }
            Some("named") => {
                keys(params, &["kind", "title", "foreground"])?;
                let Some(title) = params["title"].as_str().filter(|s| {
                    !s.trim().is_empty()
                        && s.chars().count() <= 128
                        && !s.chars().any(char::is_control)
                }) else {
                    return Err("Invalid window title.".into());
                };
                let foreground = params["foreground"]
                    .as_bool()
                    .ok_or("Missing window delivery.")?;
                let windows = identity::inventory()?;
                // Never silently select the first match from a truncated list.
                if windows.len() >= identity::MAX_WINDOWS {
                    return Ok(json!({"unavailable":"window"}));
                }
                let mut matches = windows.into_iter().filter(|w| w.title == title);
                let (Some(w), None) = (matches.next(), matches.next()) else {
                    return Ok(json!({"unavailable":"window"}));
                };
                if !identity::get(w.hwnd as _)
                    .is_ok_and(|now| w.same(&now) && now.title == title)
                {
                    return Ok(json!({"unavailable":"window"}));
                }
                self.pin(w, foreground)
            }
            Some("desktop") => {
                keys(params, &["kind"])?;
                self.selected = None;
                self.windows.clear();
                self.background = false;
                self.check()?;
                Ok(
                    json!({"scope":"displays","layout":self.layout.id,"delivery":"foreground"}),
                )
            }
            _ => Err("Unknown computer target.".into()),
        }
    }
    fn display_label(&self) -> String {
        if self.displays {
            match self.layout.monitors.len() {
                1 => "your display".into(),
                2 => "both displays".into(),
                count => format!("all {count} displays"),
            }
        } else {
            "your primary display".into()
        }
    }
    pub fn title(&self) -> String {
        if !self.active {
            "Homelab · Computer access".into()
        } else if self.whole {
            format!("Homelab · Sharing {}", self.display_label())
        } else {
            "Homelab · Sharing one window".into()
        }
    }
    pub fn present(&self) -> Value {
        let label = self.display_label();
        let seconds = (if self.active {
            self.session_deadline
        } else {
            self.consent_deadline
        })
        .saturating_duration_since(Instant::now())
        .as_secs_f64()
        .ceil() as u64;
        let mode = if self.control { "control" } else { "view" };
        let title = if self.active {
            if self.whole {
                format!(
                    "Mira {} {label}",
                    if self.control {
                        "can control"
                    } else {
                        "is viewing"
                    }
                )
            } else {
                if self.background {
                    "Mira · Background control"
                } else if self.control {
                    "Mira · Window control"
                } else {
                    "Mira · Viewing window"
                }
                .into()
            }
        } else {
            format!(
                "Allow Mira to {mode} {}?",
                if self.whole { &label } else { "one window" }
            )
        };
        let mut detail = if self.active {
            if self.whole {
                "Visible apps and notifications are shared."
            } else {
                "Only the selected window is shared."
            }
            .to_owned()
        } else if self.whole {
            format!("Mira can see all apps and notifications on {label}.")
        } else {
            "Mira can see this window, including its tabs.".into()
        };
        if !self.active {
            if self.displays && self.control {
                detail.push_str(" She can use your mouse and keyboard.");
            }
            detail.push_str(if self.keep_open {
                " Sharing continues between replies until you stop, lock the PC or disconnect."
            } else {
                " Access ends with this run, within five minutes."
            });
        }
        let status = if self.active {
            if self.keep_open {
                if self.selected.is_some() {
                    "Ongoing"
                } else {
                    "Shared between replies"
                }
                .into()
            } else {
                format!("{seconds}s left")
            }
        } else {
            format!("This request expires in {seconds} seconds.")
        };
        let selected = self
            .selected
            .map(|i| self.windows[i].label())
            .unwrap_or_default();
        let permission = if !self.control || self.displays {
            ""
        } else if self.whole {
            "Allow Mira to click and type across apps on my primary display."
        } else {
            "Bring this window forward to click and type. Leave unchecked for background clicks only."
        };
        let windows = self
            .windows
            .iter()
            .enumerate()
            .map(|(index, window)| {
                json!({
                    "value": index.to_string(),
                    "label": window.label(),
                    "disabled": self.destroyed.contains(&window.hwnd),
                })
            })
            .collect::<Vec<_>>();
        json!({
            "kind": "consent",
            "active": self.active,
            "title": title,
            "origin": self.origin,
            "detail": detail,
            "status": status,
            "control": self.control,
            "pickWindow": !self.whole,
            "foregroundLabel": permission,
            "windows": windows,
            "selected": selected,
        })
    }
}
