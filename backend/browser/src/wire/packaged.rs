//! Messages exchanged only with the packaged chrome and local dialog documents.
use super::{Flag, Integer, Text, string_choices, tabs::Tabs, viewer::Viewport};
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use uuid::Uuid;

#[derive(PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChromeState {
    pub tabs: Tabs,
    pub busy: bool,
    pub downloads: bool,
    pub warning: Option<String>,
    pub focus_address: u64,
    pub document_id: Uuid,
    pub device_toolbar: bool,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum ChromeMessage {
    Ready { ready: Flag<true> },
    Height { height: Integer<1, 240> },
    Command { command: ChromeCommand },
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ChromeCommand {
    Open {
        #[serde(
            default,
            deserialize_with = "super::defined",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "Text<1,2048,false>")]
        url: Option<Text<1, 2048, false>>,
    },
    Select {
        tab_id: Uuid,
    },
    Close {
        tab_id: Uuid,
    },
    Navigate {
        tab_id: Uuid,
        url: Text<1, 2048, false>,
    },
    Back {
        tab_id: Uuid,
    },
    Forward {
        tab_id: Uuid,
    },
    Reload {
        tab_id: Uuid,
    },
    Devtools {
        tab_id: Uuid,
    },
    Downloads {
        tab_id: Uuid,
    },
    SaveToChat {
        tab_id: Uuid,
    },
    DeviceToolbar {
        tab_id: Uuid,
    },
    MatchViewport {
        tab_id: Uuid,
        document_id: Uuid,
    },
    SetViewport {
        tab_id: Uuid,
        document_id: Uuid,
        viewport: Viewport,
    },
}
impl ChromeCommand {
    pub fn valid(&self) -> bool {
        match self {
            Self::SetViewport { viewport, .. } => viewport.valid(),
            _ => true,
        }
    }
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConsentState {
    pub kind: Consent,
    pub active: bool,
    pub title: String,
    pub origin: String,
    pub detail: String,
    pub status: String,
    pub control: bool,
    pub pick_window: bool,
    pub foreground_label: String,
    pub windows: Vec<WindowChoice>,
    pub selected: String,
}
string_choices!(Consent { Consent: "consent" });
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WindowChoice {
    pub value: String,
    pub label: String,
    pub disabled: bool,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DesktopNotice {
    pub session: u64,
    pub revision: u64,
    pub kind: Notice,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = 100))]
    pub percent: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub offline: Option<bool>,
    pub title: String,
    pub detail: String,
}
string_choices!(Notice {
    Offer: "offer",
    Progress: "progress",
    Notice: "notice",
    Recovery: "recovery"
});
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Dialog {
    Consent(ConsentState),
    Notice(DesktopNotice),
}
pub struct Decision;
impl Decision {
    pub fn accepts(s: &str) -> bool {
        if s.len() > 24 {
            return false;
        }
        if matches!(s, "ready" | "stop") {
            return true;
        }
        let parts: Vec<_> = s.split(':').collect();
        match parts.as_slice() {
            ["allow", target, "background"] => digits(target),
            ["allow", target, "yes" | "no"] => *target == "screen" || digits(target),
            ["accept" | "dismiss" | "retry", version] => digits(version),
            _ => false,
        }
    }
}
fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}
impl JsonSchema for Decision {
    fn schema_name() -> Cow<'static, str> {
        "DialogDecision".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        schemars::json_schema!({"type":"string","maxLength":24,"pattern":"^(ready|stop|(dismiss|retry|accept):[0-9]+|allow:(screen|[0-9]+):(yes|no)|allow:[0-9]+:background)$"})
    }
}
