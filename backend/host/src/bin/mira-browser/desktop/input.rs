use super::*;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Gesture {
    frame: Frame,
    input: Action,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    width: u16,
    height: u16,
}
#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Action {
    ClickAt {
        x: u16,
        y: u16,
        button: Button,
        count: u8,
    },
    Move {
        x: u16,
        y: u16,
    },
    Drag {
        x: u16,
        y: u16,
        to_x: u16,
        to_y: u16,
    },
    Scroll {
        x: u16,
        y: u16,
        delta_x: i16,
        delta_y: i16,
    },
    Key {
        key: String,
        modifiers: Vec<String>,
    },
    TypeText {
        text: String,
    },
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Button {
    Left,
    Middle,
    Right,
}
impl Frame {
    fn point(&self, x: u16, y: u16) -> io::Result<Vec<String>> {
        if x >= self.width || y >= self.height {
            return Err(invalid());
        }
        Ok(vec!["mousemove".into(), x.to_string(), y.to_string()])
    }
}
fn key(name: &str) -> bool {
    (name.len() == 1
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
        || matches!(
            name,
            "BackSpace"
                | "Tab"
                | "Return"
                | "Escape"
                | "space"
                | "Delete"
                | "Home"
                | "End"
                | "Left"
                | "Right"
                | "Up"
                | "Down"
                | "Page_Up"
                | "Page_Down"
                | "F1"
                | "F2"
                | "F3"
                | "F4"
                | "F5"
                | "F6"
                | "F7"
                | "F8"
                | "F9"
                | "F10"
                | "F11"
                | "F12"
        )
}
fn drag(
    mut commands: Vec<String>,
    x: u16,
    y: u16,
    to_x: u16,
    to_y: u16,
) -> io::Result<()> {
    // The helper owns no authority outside this guest. Closing stdin releases button 1 even on cancellation.
    let mut release = Command::new(std::env::current_exe()?)
        .arg("release-drag")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    commands.extend(["mousedown".into(), "1".into()]);
    for step in 1..=12 {
        let coordinate = |a: u16, b: u16| {
            ((i32::from(a) * (12 - step) + i32::from(b) * step + 6) / 12).to_string()
        };
        commands.extend([
            "mousemove".into(),
            coordinate(x, to_x),
            coordinate(y, to_y),
            "sleep".into(),
            "0.02".into(),
        ]);
    }
    let result = xdo(commands);
    drop(release.stdin.take());
    if !release.wait()?.success() {
        return Err(invalid());
    }
    result
}
pub(super) fn perform(gesture: Gesture) -> io::Result<()> {
    let Gesture { frame, input } = gesture;
    if !(1..=8192).contains(&frame.width) || !(1..=8192).contains(&frame.height) {
        return Err(invalid());
    }
    let args = match input {
        Action::Move { x, y } => frame.point(x, y)?,
        Action::ClickAt {
            x,
            y,
            button,
            count,
        } => {
            if !(1..=2).contains(&count) {
                return Err(invalid());
            }
            let mut args = frame.point(x, y)?;
            let number = match button {
                Button::Left => "1",
                Button::Middle => "2",
                Button::Right => "3",
            };
            args.extend([
                "click".into(),
                "--repeat".into(),
                count.to_string(),
                "--delay".into(),
                "100".into(),
                number.into(),
            ]);
            args
        }
        Action::Scroll {
            x,
            y,
            delta_x,
            delta_y,
        } => {
            let mut args = frame.point(x, y)?;
            for (delta, positive, negative) in [(delta_y, "5", "4"), (delta_x, "7", "6")]
            {
                let steps = delta.unsigned_abs();
                if steps > 2400 {
                    return Err(invalid());
                }
                if steps != 0 {
                    args.extend([
                        "click".into(),
                        "--repeat".into(),
                        steps.div_ceil(120).to_string(),
                        "--delay".into(),
                        "10".into(),
                        if delta > 0 { positive } else { negative }.into(),
                    ]);
                }
            }
            args
        }
        Action::Drag { x, y, to_x, to_y } => {
            frame.point(to_x, to_y)?;
            return drag(frame.point(x, y)?, x, y, to_x, to_y);
        }
        Action::Key {
            key: name,
            mut modifiers,
        } => {
            if !key(&name)
                || modifiers.len() > 4
                || modifiers
                    .iter()
                    .any(|s| !matches!(s.as_str(), "ctrl" | "shift" | "alt" | "super"))
            {
                return Err(invalid());
            }
            modifiers.push(name);
            vec!["key".into(), "--clearmodifiers".into(), modifiers.join("+")]
        }
        Action::TypeText { text } => {
            if text.is_empty()
                || text.contains('\0')
                || text.encode_utf16().count() > 4000
            {
                return Err(invalid());
            }
            return paste(&text);
        }
    };
    xdo(args)
}
