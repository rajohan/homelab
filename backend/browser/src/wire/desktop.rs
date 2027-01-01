//! Native dashboard IPC protocol v1. The receiving WebView separately authenticates its document.
use super::{Integer, string_choices};
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Deserializer, Serialize, de::Error};
use std::borrow::Cow;
use uuid::Uuid;

const UUID_PATTERN: &str =
    "^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$";
fn canonical(s: &str) -> Option<Uuid> {
    Uuid::try_parse(s).ok().filter(|u| u.to_string() == s)
}
fn canonical_uuid<'de, D: Deserializer<'de>>(d: D) -> Result<Uuid, D::Error> {
    let s = String::deserialize(d)?;
    canonical(&s).ok_or_else(|| D::Error::custom("Invalid canonical UUID"))
}
fn uuid_schema(_: &mut SchemaGenerator) -> Schema {
    schemars::json_schema!({"type":"string","format":"uuid","pattern":UUID_PATTERN})
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(transparent)]
pub struct Version(#[schemars(extend("const"=1))] Integer<1, 1>);

string_choices!(DesktopType {
    Desktop: "mira-desktop"
});
string_choices!(EventType {
    Browser: "mira-native-browser"
});
string_choices!(NativeEvent {
    FocusAddress: "focusAddress",
    PresentationChanged: "presentationChanged"
});

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(deny_unknown_fields)]
pub struct Request {
    #[serde(rename = "type")]
    pub kind: DesktopType,
    pub protocol: Version,
    #[serde(deserialize_with = "canonical_uuid")]
    #[schemars(schema_with = "uuid_schema")]
    pub id: Uuid,
    #[serde(flatten)]
    pub action: Action,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Action {
    State {},
    Connect {},
    Stop {},
    Forget {},
    Update {},
    Startup {},
    SetStartup {
        enabled: bool,
    },
    InspectSetup {},
    VerifySsh {
        #[serde(deserialize_with = "canonical_uuid")]
        #[schemars(schema_with = "uuid_schema")]
        computer: Uuid,
        fingerprint: String,
        #[schemars(length(max = 12))]
        hosts: Vec<String>,
    },
    SetUpSsh {
        #[serde(deserialize_with = "canonical_uuid")]
        #[schemars(schema_with = "uuid_schema")]
        computer: Uuid,
    },
    ConnectNas {},
    EditorSync {
        restore: bool,
        #[serde(deserialize_with = "canonical_uuid")]
        #[schemars(schema_with = "uuid_schema")]
        computer: Uuid,
        #[serde(deserialize_with = "canonical_uuid")]
        #[schemars(schema_with = "uuid_schema")]
        grant: Uuid,
    },
    SetPrereleases {
        enabled: bool,
    },
    Pair {
        ticket: PairTicket,
        #[serde(default)]
        chat: bool,
    },
    ChatComputer {
        #[serde(deserialize_with = "canonical_uuid")]
        #[schemars(schema_with = "uuid_schema")]
        computer: Uuid,
        enabled: bool,
    },
    EmbedBrowser {
        #[serde(deserialize_with = "canonical_uuid")]
        #[schemars(schema_with = "uuid_schema")]
        ticket: Uuid,
        #[serde(flatten)]
        geometry: Geometry,
    },
    PositionBrowser {
        #[serde(deserialize_with = "canonical_uuid")]
        #[schemars(schema_with = "uuid_schema")]
        ticket: Uuid,
        #[serde(flatten)]
        geometry: Geometry,
    },
    HideBrowser {
        #[serde(deserialize_with = "canonical_uuid")]
        #[schemars(schema_with = "uuid_schema")]
        ticket: Uuid,
    },
    AllowBrowserForeground {
        #[serde(deserialize_with = "canonical_uuid")]
        #[schemars(schema_with = "uuid_schema")]
        ticket: Uuid,
    },
}
#[derive(Serialize)]
#[serde(transparent)]
pub struct PairTicket(pub String);
impl<'de> Deserialize<'de> for PairTicket {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        if s.strip_prefix("mira_pair_")
            .and_then(|s| s.split_once('.'))
            .is_some_and(|(id, secret)| {
                canonical(id).is_some()
                    && secret.len() == 43
                    && secret
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            })
        {
            Ok(Self(s))
        } else {
            Err(D::Error::custom("Invalid pairing ticket"))
        }
    }
}
impl JsonSchema for PairTicket {
    fn schema_name() -> Cow<'static, str> {
        "PairTicket".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        schemars::json_schema!({"type":"string","pattern":format!("^mira_pair_{}\\.[A-Za-z0-9_-]{{43}}$",UUID_PATTERN.trim_start_matches('^').trim_end_matches('$'))})
    }
}
#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Geometry {
    #[schemars(range(max = 32768))]
    pub x: u32,
    #[schemars(range(max = 32768))]
    pub y: u32,
    #[schemars(range(max = 32768))]
    pub width: u32,
    #[schemars(range(max = 32768))]
    pub height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "menu_edges")]
    pub menu_edges: Option<Vec<u32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 3))]
    pub zoom: Option<f64>,
}
fn menu_edges(_: &mut SchemaGenerator) -> Schema {
    let mut lengths = vec![serde_json::json!({"type":"null"})];
    for rectangles in 1..=8 {
        lengths.push(serde_json::json!({
            "type":"array", "items":{"type":"integer", "minimum":0, "maximum":32768},
            "minItems":rectangles * 4, "maxItems":rectangles * 4
        }));
    }
    schemars::json_schema!({"anyOf":lengths})
}
impl Geometry {
    fn valid(&self) -> bool {
        [self.x, self.y, self.width, self.height]
            .iter()
            .all(|n| *n <= 32768)
            && self.menu_edges.as_ref().is_none_or(|e| {
                (4..=32).contains(&e.len())
                    && e.len() % 4 == 0
                    && e.iter().all(|n| *n <= 32768)
            })
            && self.zoom.is_none_or(|z| (1.0..=3.0).contains(&z))
    }
}
impl Request {
    pub fn valid(&self) -> bool {
        match &self.action {
            Action::EmbedBrowser { geometry, .. }
            | Action::PositionBrowser { geometry, .. } => geometry.valid(),
            _ => true,
        }
    }
}
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Setup {
    pub available: bool,
    pub running: bool,
    pub failed: bool,
    #[schemars(extend("x-maxUtf16Length"=512))]
    pub message: String,
}

#[derive(Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum LocalSsh {
    Disconnected,
    Missing,
    Locked,
    Unavailable,
    Configured,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetupReport {
    pub computer: Option<Uuid>,
    pub mapped: bool,
    pub drive_error: Option<String>,
    pub ssh: LocalSsh,
    pub ssh_error: Option<String>,
    pub fingerprint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offer: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked_hosts: Option<Vec<String>>,
    pub accessible: Vec<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetupCheck {
    pub checking: bool,
    pub can_refresh: bool,
    pub report: Option<SetupReport>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("additionalProperties"=true))]
pub struct State {
    #[schemars(extend("x-maxUtf16Length"=512))]
    pub message: String,
    pub computer_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub chat_control: Option<bool>,
    pub busy: bool,
    pub can_start: bool,
    pub can_stop: bool,
    pub can_update: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = 100))]
    pub update_percent: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Setup")]
    pub setup: Option<Setup>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "SetupCheck")]
    pub setup_check: Option<SetupCheck>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub start_on_login: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub include_prereleases: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub can_change_prereleases: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub native_browser: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub browser_attached: Option<bool>,
}
#[derive(Serialize, JsonSchema)]
#[schemars(extend("additionalProperties"=true))]
pub struct Reply<'a> {
    #[serde(rename = "type")]
    pub kind: DesktopType,
    pub protocol: Version,
    pub id: Uuid,
    pub state: State,
    #[schemars(extend("x-maxUtf16Length"=512))]
    pub error: Option<&'a str>,
}
impl Default for Version {
    fn default() -> Self {
        Self(Integer(1))
    }
}
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Event {
    #[serde(rename = "type")]
    pub kind: EventType,
    pub protocol: Version,
    pub action: NativeEvent,
}

#[derive(Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VerificationInput {
    Closed(
        #[schemars(regex(
            pattern = r"^browser-verification-closed:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$"
        ))]
        String,
    ),
    Bounds(
        (
            Integer<0, 2147483647>,
            Integer<0, 2147483647>,
            Integer<1, 32768>,
            Integer<1, 32768>,
        ),
    ),
}
#[derive(Serialize, JsonSchema)]
#[serde(transparent)]
pub struct CancelVerification(
    #[schemars(regex(
        pattern = r"^cancel-browser-verification:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$"
    ))]
    pub String,
);
impl CancelVerification {
    pub fn for_id(id: Uuid) -> Self {
        Self(format!("cancel-browser-verification:{id}"))
    }
}
