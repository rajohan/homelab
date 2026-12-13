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
use std::{collections::HashSet, time::Instant};
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Incoming {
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
    pub origin: String,
    pub control: bool,
    pub whole: bool,
    pub displays: bool,
    pub keep_open: bool,
    pub windows: Vec<Identity>,
    pub destroyed: HashSet<usize>,
    pub selected: Option<usize>,
    pub active: bool,
    pub consent_deadline: Instant,
    pub session_deadline: Instant,
    layout: Layout,
    desktop: DesktopSession,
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
        let deadlines = deadlines::verify(
            &input.consent_expires_at,
            &input.expires_at,
            input.keep_open,
        )?;
        let desktop = ready_desktop()?;
        let layout = Layout::current()?;
        Ok(Self {
            origin: input.origin,
            control: input.mode == "control",
            whole: input.scope != "window",
            displays: input.scope == "displays",
            keep_open: input.keep_open,
            consent_deadline: deadlines.selection,
            session_deadline: deadlines.session,
            windows: vec![],
            destroyed: HashSet::new(),
            selected: None,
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
        if self.active
            || !matches!(*answer, "yes" | "no")
            || self.control && !self.displays && *answer != "yes"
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
            json!({"executable":w.exe,"pid":w.pid,"windowId":w.hwnd.to_string(),"startedAt":w.started.to_string(),"delivery":"foreground"})
        };
        self.active = true;
        Ok(Some(target))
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
                "Computer access is active".into()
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
            format!(
                "Everything visible on {label} is shared, including other apps and notifications."
            )
        } else {
            "Choose a window to share. Its contents, including tabs, may be visible to Mira.".into()
        };
        if !self.active {
            if self.displays && self.control {
                detail.push_str(&format!(
                    " Allow control lets Mira click and type across {label}."
                ));
            }
            detail.push_str(if self.keep_open {
                " Access stays open between replies until you stop it, lock the PC or disconnect."
            } else {
                " Access ends with this run, within five minutes."
            });
        }
        let status = if self.active {
            if self.keep_open {
                "Access stays open between replies. Use Stop access to take over.".into()
            } else {
                format!(
                    "Access allowed · {seconds} seconds remaining. Use Stop access to take over."
                )
            }
        } else {
            format!("This request expires in {seconds} seconds.")
        };
        let selected = self
            .selected
            .map(|i| {
                format!(
                    "{} · {}",
                    self.windows[i].label(),
                    if self.control {
                        "View and control"
                    } else {
                        "View only"
                    }
                )
            })
            .unwrap_or_default();
        let permission = if !self.control || self.displays {
            ""
        } else if self.whole {
            "Allow Mira to click and type across apps on my primary display."
        } else {
            "Allow Mira to bring this window forward while clicking or typing."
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
