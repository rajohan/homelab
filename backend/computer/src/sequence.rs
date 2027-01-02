//! Validated by the tool, the paired supervisor and the window driver.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, JsonSchema)]
#[schemars(rename = "ComputerStep")]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Step {
    /// Click a location visible in the original window frame.
    Click { x: u16, y: u16 },
    /// Finish by typing into the native text field focused by the last click.
    Type { text: String },
    /// Move in one focused app. Adjacent holds keep common keys down.
    Hold {
        /// Up to four letters, digits, arrows (up/down/left/right) or space.
        /// Use [] for mouse movement alone. No modifiers or system shortcuts.
        #[schemars(length(max = 4))]
        keys: Vec<String>,
        #[schemars(range(min = 16, max = 2000))]
        duration_ms: u16,
        /// Horizontal mouse motion over this interval, positive to the right.
        #[serde(default)]
        #[schemars(range(min = -1024, max = 1024))]
        dx: i16,
        /// Vertical mouse motion over this interval, positive downwards.
        #[serde(default)]
        #[schemars(range(min = -1024, max = 1024))]
        dy: i16,
    },
}

// Key names map to non-modifier Windows virtual keys only. Validate their
// numeric identities so different spellings cannot put a key down twice.
pub fn key_code(key: &str) -> Option<u16> {
    match key {
        "space" => Some(0x20),
        "left" => Some(0x25),
        "up" => Some(0x26),
        "right" => Some(0x27),
        "down" => Some(0x28),
        _ => match key.as_bytes() {
            [byte] if byte.is_ascii_alphanumeric() => {
                Some(u16::from(byte.to_ascii_uppercase()))
            }
            _ => None,
        },
    }
}

pub fn valid(steps: &[Step], width: usize, height: usize) -> bool {
    if !(1..=6).contains(&steps.len()) {
        return false;
    }
    let movement = matches!(steps[0], Step::Hold { .. });
    let mut duration = 0_u32;
    for (i, step) in steps.iter().enumerate() {
        match step {
            Step::Hold {
                keys,
                duration_ms,
                dx,
                dy,
            } if movement => {
                duration += u32::from(*duration_ms);
                if duration > 2000
                    || *duration_ms < 16
                    || dx.unsigned_abs() > 1024
                    || dy.unsigned_abs() > 1024
                    || keys.len() > 4
                    || (keys.is_empty() && *dx == 0 && *dy == 0)
                {
                    return false;
                }
                for (index, key) in keys.iter().enumerate() {
                    if key_code(key).is_none()
                        || keys[..index].iter().any(|k| k.eq_ignore_ascii_case(key))
                    {
                        return false;
                    }
                }
            }
            Step::Click { x, y }
                if !movement
                    && steps.len() >= 2
                    && usize::from(*x) < width
                    && usize::from(*y) < height => {}
            Step::Type { text }
                if !movement
                    && i > 0
                    && i + 1 == steps.len()
                    && !text.is_empty()
                    && !text.chars().any(char::is_control)
                    && text.encode_utf16().count() <= 4096 => {}
            _ => return false,
        }
    }
    true
}
