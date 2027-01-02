//! Shared by the server and the paired Windows supervisor. No arbitrary driver methods.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[path = "sequence.rs"]
pub(super) mod sequence;

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum ComputerTarget {
    /// Return only temporary window choices. This gives no input authority.
    Windows,
    /// Select this window for background work without raising it.
    Window { id: Uuid },
    /// Work visually in this window only, while it has foreground focus.
    Foreground { id: Uuid },
    /// Select a single exact window title supplied by the operator. No partial matches.
    Named {
        #[schemars(length(min = 1, max = 128))]
        title: String,
        /// True only for an already focused window. Otherwise stay in the background.
        foreground: bool,
    },
    /// Return explicitly to foreground control of the shared displays.
    Desktop,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Observe {
    /// In direct chat, switch the current target. Omit to stay on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<ComputerTarget>,
    /// Prefer labeled controls for a single window. Fall back to a fresh frame when needed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub elements_only: bool,
    /// Request a smaller window or display frame for motion and quick checks.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub compact: bool,
    /// For an explicit monitoring request, wake the model on a change or after this many seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 120))]
    pub watch_seconds: Option<u8>,
    /// Compare with the last observation on the PC. Returns only a status and invalidates input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes_since: Option<Uuid>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "comparison", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Comparison {
    Changed,
    Unchanged,
    Expired,
}

/// An identified window can be minimized or have unstable bounds.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "unavailable", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Unavailable {
    Window,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Operation {
    Observe(Observe),
    #[serde(untagged)]
    Input(Input),
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum Key {
    Enter,
    Tab,
    ShiftTab,
    Escape,
    Space,
    Backspace,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    Left,
    Right,
    Up,
    Down,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum Direction {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Input {
    /// One focused app window in direct chat. Use 1-6 holds totaling at most
    /// 2000 ms, or 2-6 steps of visible clicks with optional typing as the last step.
    Sequence {
        observation_id: Uuid,
        #[schemars(length(min = 1, max = 6))]
        steps: Vec<sequence::Step>,
    },
    Click {
        observation_id: Uuid,
        x: u16,
        y: u16,
    },
    ClickElement {
        observation_id: Uuid,
        element_token: String,
    },
    Type {
        observation_id: Uuid,
        /// In a background window, replace the entire value of this text_field.
        /// Omit for ordinary foreground typing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        element_token: Option<String>,
        text: String,
    },
    Move {
        observation_id: Uuid,
        x: u16,
        y: u16,
    },
    DoubleClick {
        observation_id: Uuid,
        x: u16,
        y: u16,
    },
    RightClick {
        observation_id: Uuid,
        x: u16,
        y: u16,
    },
    Scroll {
        observation_id: Uuid,
        x: u16,
        y: u16,
        direction: Direction,
        #[schemars(range(min = 1, max = 8))]
        ticks: u8,
    },
    Drag {
        observation_id: Uuid,
        x: u16,
        y: u16,
        to_x: u16,
        to_y: u16,
    },
    Press {
        observation_id: Uuid,
        key: Key,
    },
    /// Show the operator where to look. Never moves the system pointer.
    Point {
        observation_id: Uuid,
        x: u16,
        y: u16,
    },
    /// Outline a region of the observed frame, without sending input.
    Highlight {
        observation_id: Uuid,
        x: u16,
        y: u16,
        width: u16,
        height: u16,
    },
}

fn text_field(token: &str) -> bool {
    token.len() == 32
        && token
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

pub(super) fn control(token: &str, role: &str, background: bool) -> bool {
    element(token) || background && role == "text_field" && text_field(token)
}

fn element(token: &str) -> bool {
    token.len() <= 32
        && token
            .strip_prefix('s')
            .and_then(|s| s.split_once(':'))
            .is_some_and(|(a, b)| {
                a.len() == 8
                    && a.bytes()
                        .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
                    && !b.is_empty()
                    && b.bytes().all(|c| c.is_ascii_digit())
            })
}

impl Operation {
    pub fn action(&self) -> &'static str {
        match self {
            Self::Observe(_) => "observe",
            Self::Input(input) => match input {
                Input::Sequence { .. } => "sequence",
                Input::Click { .. } => "click",
                Input::ClickElement { .. } => "click_element",
                Input::Type { .. } => "type",
                Input::Move { .. } => "move",
                Input::DoubleClick { .. } => "double_click",
                Input::RightClick { .. } => "right_click",
                Input::Scroll { .. } => "scroll",
                Input::Drag { .. } => "drag",
                Input::Press { .. } => "press",
                Input::Point { .. } => "point",
                Input::Highlight { .. } => "highlight",
            },
        }
    }
    pub fn permitted(&self, mode: &str, scope: &str, automatic: bool) -> bool {
        if !matches!(mode, "control" | "view")
            || !matches!(scope, "window" | "desktop" | "displays")
        {
            return false;
        }
        let chat = automatic && mode == "control" && scope == "displays";
        let input = match self {
            Self::Input(input) => input,
            Self::Observe(options) => {
                if let Some(target) = &options.target {
                    if !chat || options.changes_since.is_some() {
                        return false;
                    }
                    match target {
                        ComputerTarget::Windows => {
                            return !options.elements_only
                                && !options.compact
                                && options.watch_seconds.is_none();
                        }
                        ComputerTarget::Named { title, .. }
                            if title.trim().is_empty()
                                || title.chars().count() > 128
                                || title.chars().any(char::is_control) =>
                        {
                            return false;
                        }
                        ComputerTarget::Foreground { id }
                        | ComputerTarget::Window { id }
                            if id.is_nil() =>
                        {
                            return false;
                        }
                        _ => (),
                    }
                }
                return (!options.compact
                    || (scope == "displays" && !options.elements_only))
                    && options
                        .watch_seconds
                        .is_none_or(|seconds| (1..=120).contains(&seconds))
                    && options.changes_since.is_none_or(|id| {
                        !id.is_nil()
                            && !options.elements_only
                            && !options.compact
                            && options.watch_seconds.is_none()
                    });
            }
        };
        input.check_arguments().is_ok()
            && (input.guide()
                || mode == "control"
                    && match input {
                        Input::Sequence { .. } => chat,
                        Input::ClickElement { .. } => scope == "window" || chat,
                        Input::Type {
                            element_token: Some(_),
                            ..
                        } => chat,
                        Input::Type { .. } => true,
                        Input::Click { .. } => scope != "window",
                        _ => scope == "displays",
                    })
    }
}
// The Windows supervisor and the backend agree on which outcomes can carry
// an observation. The worker can report dispatch, never the effect in the app.
pub(super) fn sequence_result(effect: &str, sent: usize, requested: usize) -> bool {
    match effect {
        "unverified" => sent == requested,
        "refused" => sent == 0,
        "partial" => sent < requested,
        "unknown" => sent <= requested,
        _ => false,
    }
}

impl Input {
    // Validate against the largest possible frame before dispatch. The PC
    // still checks the exact frame, token membership and local permissions.
    pub(super) fn check_arguments(&self) -> Result<(), &'static str> {
        if self.fits(8192, 8192) {
            return Ok(());
        }
        Err(match self {
            Self::Sequence { .. } => {
                "No input sent. Use 1-6 holds totaling at most 2000 ms, or 2-6 steps consisting of clicks and an optional final single-line type. Do not mix movement and clicks."
            }
            Self::Type {
                element_token: Some(token),
                ..
            } if !text_field(token) => {
                "No input sent. For background typing, copy the exact text_field token from a fresh elementsOnly observation. Omit elementToken for foreground typing."
            }
            Self::Type { .. } => "No input sent. Use 1 to 4096 UTF-16 units without NUL.",
            Self::ClickElement { .. } => {
                "No click sent. Use a clickable control token from a fresh observation. A text_field token is for type only."
            }
            _ => {
                "No input sent. Check gesture parameters and coordinates against a fresh observation."
            }
        })
    }

    pub fn observation(&self) -> Uuid {
        match self {
            Self::Sequence { observation_id, .. }
            | Self::Click { observation_id, .. }
            | Self::ClickElement { observation_id, .. }
            | Self::Type { observation_id, .. }
            | Self::Move { observation_id, .. }
            | Self::RightClick { observation_id, .. }
            | Self::DoubleClick { observation_id, .. }
            | Self::Scroll { observation_id, .. }
            | Self::Press { observation_id, .. }
            | Self::Drag { observation_id, .. }
            | Self::Point { observation_id, .. }
            | Self::Highlight { observation_id, .. } => *observation_id,
        }
    }
    pub fn guide(&self) -> bool {
        matches!(self, Self::Point { .. } | Self::Highlight { .. })
    }
    pub fn fits(&self, width: usize, height: usize) -> bool {
        let inside =
            |x: &u16, y: &u16| usize::from(*x) < width && usize::from(*y) < height;
        match self {
            Self::Sequence { steps, .. } => sequence::valid(steps, width, height),
            Self::Click { x, y, .. }
            | Self::Move { x, y, .. }
            | Self::DoubleClick { x, y, .. }
            | Self::RightClick { x, y, .. }
            | Self::Point { x, y, .. } => inside(x, y),
            Self::Highlight {
                x,
                y,
                width: w,
                height: h,
                ..
            } => {
                *w > 0
                    && *h > 0
                    && usize::from(*x) + usize::from(*w) <= width
                    && usize::from(*y) + usize::from(*h) <= height
            }
            Self::Scroll { x, y, ticks, .. } => inside(x, y) && (1..=8).contains(ticks),
            Self::Drag {
                x, y, to_x, to_y, ..
            } => inside(x, y) && inside(to_x, to_y) && (x, y) != (to_x, to_y),
            Self::ClickElement { element_token, .. } => element(element_token),
            Self::Type {
                text,
                element_token,
                ..
            } => {
                element_token.as_deref().is_none_or(text_field)
                    && !text.is_empty()
                    && !text.contains('\0')
                    && text.encode_utf16().count() <= 4096
            }
            Self::Press { .. } => true,
        }
    }
}
