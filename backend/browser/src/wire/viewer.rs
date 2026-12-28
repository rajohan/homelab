//! Bounded viewer messages. Permissions and binding to the live document are checked by each host.
use super::{Flag, Integer, Text, defined, string_choices};
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Deserializer, Serialize, de::Error};
use std::borrow::Cow;
use uuid::Uuid;

pub type Coord = Integer<0, 8191>;
pub type Delta = Integer<-2400, 2400>;
/// Maximum UTF-16 code units in one operator text transfer, matching JS string length.
pub const CLIPBOARD_UNITS: usize = 8192;
pub type ClipboardText = Text<0, CLIPBOARD_UNITS, false>;
string_choices!(Button {
    Left: "left",
    Middle: "middle",
    Right: "right"
});
string_choices!(Modifier {
    Ctrl: "ctrl",
    Alt: "alt",
    Shift: "shift",
    Super: "super"
});
string_choices!(SizeMode {
    Mobile: "mobile",
    Desktop: "desktop",
    Panel: "panel"
});
string_choices!(Presentation {
    Native: "native",
    Stream: "stream"
});
string_choices!(SurfaceMode {
    Available: "available",
    Embedded: "embedded",
    Detached: "detached"
});

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Clipboard {
    Copy {},
    Paste {
        #[schemars(with = "ClipboardText")]
        text: String,
    },
    /// Selects all of the focused field, or of the page.
    Select {},
    /// Reads an image the page shows, by its address.
    Image {
        #[schemars(schema_with = "link")]
        url: String,
    },
}
impl Clipboard {
    pub fn valid(&self) -> bool {
        match self {
            Self::Paste { text } => text.encode_utf16().count() <= CLIPBOARD_UNITS,
            Self::Image { url } => crate::web_address(url).is_some(),
            _ => true,
        }
    }
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum ClipboardReply {
    Text {
        ok: Flag<true>,
        text: ClipboardText,
    },
    /// The bytes of the image, in base64.
    Image {
        ok: Flag<true>,
        #[schemars(length(min = 4, max = IMAGE_TEXT), pattern(r"^[A-Za-z0-9+/]+={0,2}$"))]
        image: String,
    },
    Unavailable {
        ok: Flag<false>,
    },
}
/// The longest base64 text of an image for the clipboard.
pub const IMAGE_TEXT: usize = crate::page::IMAGE.div_ceil(3) * 4;
impl ClipboardReply {
    /// The most bytes of a reply, an image with what wraps it.
    pub const LIMIT: usize = IMAGE_TEXT + 1024;
    /// Validate the exact reply shape without copying the image or forwarding extra fields.
    pub fn checked(value: serde_json::Value) -> Option<serde_json::Value> {
        let fields = value.as_object()?;
        let valid = match (fields.get("ok")?.as_bool()?, fields.len()) {
            (false, 1) => true,
            (true, 2) => match fields.get("text") {
                Some(text) => text.as_str()?.encode_utf16().count() <= CLIPBOARD_UNITS,
                None => valid_image(fields.get("image")?.as_str()?),
            },
            _ => false,
        };
        valid.then_some(value)
    }
}

/// A padded base64 payload that fits the clipboard after decoding.
fn valid_image(image: &str) -> bool {
    if !(4..=IMAGE_TEXT).contains(&image.len()) || !image.len().is_multiple_of(4) {
        return false;
    }
    let data = image.trim_end_matches('=');
    let padding = image.len() - data.len();
    padding <= 2
        && image.len() / 4 * 3 - padding <= crate::page::IMAGE
        && data
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum Viewport {
    Auto {
        mode: Auto,
    },
    #[schemars(extend("x-maxPixelArea" = MAX_PIXELS))]
    Sized {
        mode: SizeMode,
        width: Integer<240, 2560>,
        height: Integer<200, 2160>,
    },
}
string_choices!(Auto { Auto: "auto" });
pub const MAX_PIXELS: i64 = 4_194_304;
impl Default for Viewport {
    fn default() -> Self {
        Self::Auto { mode: Auto::Auto }
    }
}
impl Viewport {
    /// Fit a native panel into the same bounds as the viewer's explicit sizes.
    pub fn panel(width: i64, height: i64) -> Self {
        let width = width.clamp(240, 2560);
        Self::Sized {
            mode: SizeMode::Panel,
            width: Integer(width),
            height: Integer(height.clamp(200, 2160.min(MAX_PIXELS / width))),
        }
    }
    pub fn dimensions(&self) -> Option<(u32, u32)> {
        match self {
            Self::Auto { .. } => None,
            Self::Sized { width, height, .. } => Some((width.0 as u32, height.0 as u32)),
        }
    }
    pub fn mobile(&self) -> bool {
        matches!(
            self,
            Self::Sized {
                mode: SizeMode::Mobile,
                ..
            }
        )
    }
    pub fn valid(&self) -> bool {
        match self {
            Self::Auto { .. } => true,
            Self::Sized { width, height, .. } => width.0 * height.0 <= MAX_PIXELS,
        }
    }
}

const NAMED_KEYS: &[&str] = &[
    "BackSpace",
    "Tab",
    "Return",
    "Escape",
    "space",
    "Delete",
    "Home",
    "End",
    "Left",
    "Right",
    "Up",
    "Down",
    "Page_Up",
    "Page_Down",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
];
#[derive(Serialize)]
#[serde(transparent)]
pub struct Key(pub(crate) String);
impl<'de> Deserialize<'de> for Key {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        if (s.len() == 1
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
            || NAMED_KEYS.contains(&s.as_str())
        {
            Ok(Self(s))
        } else {
            Err(D::Error::custom("Invalid key"))
        }
    }
}
impl JsonSchema for Key {
    fn schema_name() -> Cow<'static, str> {
        "Key".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        let keys = (b'a'..=b'z')
            .chain(b'0'..=b'9')
            .map(|b| char::from(b).to_string())
            .chain(NAMED_KEYS.iter().map(|s| s.to_string()))
            .collect::<Vec<_>>();
        schemars::json_schema!({"type":"string","enum":keys})
    }
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Input {
    ClickAt {
        x: Coord,
        y: Coord,
        #[serde(
            default,
            deserialize_with = "defined",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "Button")]
        button: Option<Button>,
        #[serde(
            default,
            deserialize_with = "defined",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "Integer<1,2>")]
        count: Option<Integer<1, 2>>,
    },
    Move {
        x: Coord,
        y: Coord,
    },
    Drag {
        x: Coord,
        y: Coord,
        to_x: Coord,
        to_y: Coord,
    },
    Scroll {
        x: Coord,
        y: Coord,
        delta_x: Delta,
        delta_y: Delta,
    },
    Key {
        key: Key,
        #[serde(
            default,
            deserialize_with = "defined",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "Vec<Modifier>", length(max = 4))]
        modifiers: Option<Vec<Modifier>>,
    },
    TypeText {
        text: Text<1, 4000, true>,
    },
    PointerDown {
        #[serde(flatten)]
        point: Pointer,
        button: Button,
        click_count: Integer<1, 3>,
    },
    PointerUp {
        #[serde(flatten)]
        point: Pointer,
        button: Button,
        click_count: Integer<1, 3>,
    },
    PointerMove(Pointer),
    PointerCancel(Pointer),
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Pointer {
    pub gesture_id: Uuid,
    pub x: Coord,
    pub y: Coord,
    #[serde(
        default,
        deserialize_with = "defined",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<Modifier>", length(max = 4))]
    pub modifiers: Option<Vec<Modifier>>,
}
impl Input {
    pub fn valid(&self) -> bool {
        let m = match self {
            Self::Key { modifiers, .. } => modifiers,
            Self::PointerDown { point, .. }
            | Self::PointerUp { point, .. }
            | Self::PointerMove(point)
            | Self::PointerCancel(point) => &point.modifiers,
            _ => return true,
        };
        m.as_ref().is_none_or(|m| m.len() <= 4)
    }
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RequestedPreview {
    #[serde(deserialize_with = "Option::<Uuid>::deserialize")]
    #[schemars(schema_with = "Option::<Uuid>::json_schema")]
    previous_frame: Option<Uuid>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Request {
    Preview {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        previous_frame: Option<Uuid>,
    },
    Viewport {
        tab_id: Uuid,
        document_id: Uuid,
        viewport: Viewport,
        #[serde(
            default,
            deserialize_with = "defined",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "Presentation")]
        presentation: Option<Presentation>,
    },
    Foreground {
        tab_id: Uuid,
        document_id: Uuid,
    },
    Devtools {
        tab_id: Uuid,
        document_id: Uuid,
    },
    Embed {
        tab_id: Uuid,
        document_id: Uuid,
        computer_id: Uuid,
        #[serde(
            default,
            deserialize_with = "defined",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "Uuid")]
        ticket: Option<Uuid>,
        #[serde(
            default,
            deserialize_with = "defined",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "Flag<true>")]
        takeover: Option<Flag<true>>,
    },
    Context {
        tab_id: Uuid,
        document_id: Uuid,
        x: Coord,
        y: Coord,
    },
    Input {
        tab_id: Uuid,
        document_id: Uuid,
        input: Input,
        #[serde(
            default,
            deserialize_with = "defined",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "Uuid")]
        recipient: Option<Uuid>,
        #[serde(
            default,
            deserialize_with = "defined",
            skip_serializing_if = "Option::is_none"
        )]
        #[schemars(with = "RequestedPreview")]
        preview: Option<RequestedPreview>,
    },
    Clipboard {
        tab_id: Uuid,
        document_id: Uuid,
        command: Clipboard,
    },
    /// The console lines of the tab on show after the last one the viewer has.
    Console {
        after: u64,
    },
}
impl Request {
    pub fn valid(&self) -> bool {
        match self {
            Self::Viewport { viewport, .. } => viewport.valid(),
            Self::Input { input, .. } => input.valid(),
            Self::Clipboard { command, .. } => command.valid(),
            _ => true,
        }
    }
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Surface {
    pub presentation: SurfaceMode,
    pub ticket: Uuid,
    pub tab_id: Uuid,
    pub document_id: Uuid,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Window {
    pub ok: Flag<true>,
    #[serde(
        default,
        deserialize_with = "defined",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "bool")]
    pub focused: Option<bool>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Size {
    pub ok: Flag<true>,
    pub viewport: Viewport,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Context {
    #[serde(deserialize_with = "context_address")]
    #[schemars(schema_with = "nullable_link")]
    pub link: Option<String>,
    /// The address of the image at the point, if any.
    #[serde(deserialize_with = "context_address")]
    #[schemars(schema_with = "nullable_link")]
    pub image: Option<String>,
}
fn context_address<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let value = Option::<String>::deserialize(d)?;
    if value
        .as_deref()
        .is_some_and(|s| crate::web_address(s).is_none())
    {
        return Err(D::Error::custom("Invalid browser address"));
    }
    Ok(value)
}
fn link(_: &mut SchemaGenerator) -> Schema {
    schemars::json_schema!({"type":"string","format":"http-url-no-credentials","maxLength":2048})
}
fn nullable_link(generator: &mut SchemaGenerator) -> Schema {
    schemars::json_schema!({"anyOf":[link(generator),{"type":"null"}]})
}
/// The console lines of the tab on show. A viewer that last heard of another tab starts
/// afresh.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Console {
    pub tab_id: Uuid,
    #[schemars(length(max = 100))]
    pub entries: Vec<crate::diagnostics::Entry>,
}
impl Console {
    /// The largest reply: a batch of the longest lines.
    pub const LIMIT: usize = 512 * 1024;
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Moved {
    pub effect: Unverified,
}
string_choices!(Unverified {
    Unverified: "unverified"
});
