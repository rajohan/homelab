//! Shared by the server and the paired Windows supervisor. No arbitrary driver methods.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Observe {
    /// Prefer labeled controls for a single window. Fall back to a fresh frame when needed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub elements_only: bool,
    /// Request a smaller all-displays frame when fine detail is unnecessary.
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

pub(super) fn element(token: &str) -> bool {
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
    pub fn permitted(&self, mode: &str, scope: &str) -> bool {
        if !matches!(mode, "control" | "view")
            || !matches!(scope, "window" | "desktop" | "displays")
        {
            return false;
        }
        let input = match self {
            Self::Input(input) => input,
            Self::Observe(options) => {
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
        input.fits(8192, 8192)
            && (input.guide()
                || mode == "control"
                    && match input {
                        Input::ClickElement { .. } => scope == "window",
                        Input::Type { .. } => true,
                        Input::Click { .. } => scope != "window",
                        _ => scope == "displays",
                    })
    }
}
impl Input {
    pub fn observation(&self) -> Uuid {
        match self {
            Self::Click { observation_id, .. }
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
            Self::Type { text, .. } => {
                !text.is_empty()
                    && !text.contains('\0')
                    && text.encode_utf16().count() <= 4096
            }
            Self::Press { .. } => true,
        }
    }
}
