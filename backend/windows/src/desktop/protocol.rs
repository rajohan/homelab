//! The dashboard is the only WebView document allowed to invoke local operations.
use serde::Deserialize;
use serde_json::Value;
use url::Url;
use uuid::Uuid;

pub const DASHBOARD: &str = "https://dashboard.home.rajohan.no";
pub const AUTH: &str = "https://auth.rajohan.no";
pub const COMPUTER: &str = "https://computer.home.rajohan.no";

fn https(value: &str) -> Option<Url> {
    if value.len() > 8192 {
        return None;
    }
    let parsed = Url::parse(value).ok()?;
    (parsed.scheme() == "https"
        && parsed.has_host()
        && parsed.username().is_empty()
        && parsed.password().is_none())
    .then_some(parsed)
}
pub fn dashboard(value: &str) -> bool {
    https(value).is_some_and(|u| u.origin().ascii_serialization() == DASHBOARD)
}
pub fn application(value: &str) -> bool {
    https(value).is_some_and(|u| {
        matches!(u.origin().ascii_serialization().as_str(), DASHBOARD | AUTH)
    })
}
pub fn external(value: &str) -> bool {
    https(value).is_some_and(|u| {
        !matches!(u.origin().ascii_serialization().as_str(), DASHBOARD | AUTH)
    })
}
fn canonical_id(value: &str) -> Option<Uuid> {
    Uuid::try_parse(value)
        .ok()
        .filter(|id| id.to_string() == value)
}
pub struct Request {
    pub id: Uuid,
    pub action: Action,
}
pub enum Action {
    State,
    Connect,
    Stop,
    Forget,
    Pair(String),
    Update,
    Startup,
    SetStartup(bool),
    Embed(Uuid, Geometry),
    Position(Uuid, Geometry),
    Hide(Uuid),
    Foreground(Uuid),
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Geometry {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub menu_edges: Option<Vec<u32>>,
    #[serde(default)]
    pub zoom: Option<f64>,
}
impl Geometry {
    fn valid(&self) -> bool {
        [self.x, self.y, self.width, self.height]
            .iter()
            .all(|v| *v <= 32768)
            && self.menu_edges.as_ref().is_none_or(|e| {
                (4..=32).contains(&e.len())
                    && e.len() % 4 == 0
                    && e.iter().all(|v| *v <= 32768)
            })
            && self.zoom.is_none_or(|z| (1.0..=3.0).contains(&z))
    }
}

impl Request {
    pub fn parse(source: &str, current: &str, json: &str) -> Option<Self> {
        if json.len() > 4096 || !dashboard(source) || !dashboard(current) {
            return None;
        }
        let mut obj: serde_json::Map<String, Value> = serde_json::from_str(json).ok()?;
        if obj.remove("type")?.as_str()? != "mira-desktop"
            || obj.remove("protocol")?.as_u64()? != 1
        {
            return None;
        }
        let id = canonical_id(obj.remove("id")?.as_str()?)?;
        let kind = obj.remove("action")?;
        let action = match kind.as_str()? {
            "state" => Action::State,
            "connect" => Action::Connect,
            "stop" => Action::Stop,
            "forget" => Action::Forget,
            "update" => Action::Update,
            "startup" => Action::Startup,
            "setStartup" => Action::SetStartup(obj.remove("enabled")?.as_bool()?),
            "pair" => {
                let Value::String(ticket) = obj.remove("ticket")? else {
                    return None;
                };
                let (id, secret) = ticket.strip_prefix("mira_pair_")?.split_once('.')?;
                canonical_id(id)?;
                if secret.len() != 43
                    || !secret
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
                {
                    return None;
                }
                Action::Pair(ticket)
            }
            "embedBrowser"
            | "positionBrowser"
            | "hideBrowser"
            | "allowBrowserForeground" => {
                let ticket = canonical_id(obj.remove("ticket")?.as_str()?)?;
                match kind.as_str()? {
                    "hideBrowser" => Action::Hide(ticket),
                    "allowBrowserForeground" => Action::Foreground(ticket),
                    action => {
                        let geom: Geometry = serde_json::from_value(Value::Object(
                            std::mem::take(&mut obj),
                        ))
                        .ok()?;
                        if !geom.valid() {
                            return None;
                        }
                        if action == "embedBrowser" {
                            Action::Embed(ticket, geom)
                        } else {
                            Action::Position(ticket, geom)
                        }
                    }
                }
            }
            _ => return None,
        };
        if !obj.is_empty() {
            return None;
        }
        Some(Self { id, action })
    }
}
