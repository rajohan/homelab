use super::*;
pub(super) fn invalid() -> Error {
    Error::bad("Invalid desktop browser view request.")
}
fn fields(value: &Value, keys: &[&str]) -> bool {
    value
        .as_object()
        .is_some_and(|map| map.keys().all(|key| keys.contains(&key.as_str())))
}
pub(super) fn id(value: &Value) -> bool {
    value
        .as_str()
        .and_then(|s| Uuid::parse_str(s).ok())
        .is_some()
}
fn num(value: &Value, min: i64, max: i64) -> bool {
    value.as_i64().is_some_and(|v| (min..=max).contains(&v))
}
fn point(input: &Value, x: &str, y: &str) -> bool {
    num(&input[x], 0, 8191) && num(&input[y], 0, 8191)
}
fn words(value: &Value, allowed: &[&str]) -> bool {
    value.as_str().is_some_and(|s| allowed.contains(&s))
}
fn button(value: &Value) -> bool {
    words(value, &["left", "middle", "right"])
}
fn mods(value: Option<&Value>) -> bool {
    value.is_none_or(|v| {
        v.as_array().is_some_and(|m| {
            m.len() <= 4
                && m.iter()
                    .all(|i| words(i, &["ctrl", "alt", "shift", "super"]))
        })
    })
}
fn key(s: &str) -> bool {
    s.len() == 1
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        || matches!(
            s,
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
pub(super) fn viewport(v: &Value) -> bool {
    match v["mode"].as_str() {
        Some("auto") => fields(v, &["mode"]),
        Some("mobile" | "desktop" | "panel") => {
            fields(v, &["mode", "width", "height"])
                && num(&v["width"], 240, 2560)
                && num(&v["height"], 200, 2160)
                && v["width"].as_i64().unwrap_or_default()
                    * v["height"].as_i64().unwrap_or_default()
                    <= 4_194_304
        }
        _ => false,
    }
}
pub(super) fn input(i: &Value) -> bool {
    match i["action"].as_str() {
        Some("click_at") => {
            fields(i, &["action", "x", "y", "button", "count"])
                && point(i, "x", "y")
                && i.get("button").is_none_or(button)
                && i.get("count").is_none_or(|v| num(v, 1, 2))
        }
        Some("move") => fields(i, &["action", "x", "y"]) && point(i, "x", "y"),
        Some("drag") => {
            fields(i, &["action", "x", "y", "toX", "toY"])
                && point(i, "x", "y")
                && point(i, "toX", "toY")
        }
        Some("scroll") => {
            fields(i, &["action", "x", "y", "deltaX", "deltaY"])
                && point(i, "x", "y")
                && num(&i["deltaX"], -2400, 2400)
                && num(&i["deltaY"], -2400, 2400)
        }
        Some("key") => {
            fields(i, &["action", "key", "modifiers"])
                && i["key"].as_str().is_some_and(key)
                && mods(i.get("modifiers"))
        }
        Some("type_text") => {
            fields(i, &["action", "text"])
                && i["text"].as_str().is_some_and(|s| {
                    !s.is_empty() && s.encode_utf16().count() <= 4000 && !s.contains('\0')
                })
        }
        Some("pointer_down" | "pointer_up") => {
            fields(
                i,
                &[
                    "action",
                    "x",
                    "y",
                    "modifiers",
                    "gestureId",
                    "button",
                    "clickCount",
                ],
            ) && point(i, "x", "y")
                && id(&i["gestureId"])
                && mods(i.get("modifiers"))
                && button(&i["button"])
                && num(&i["clickCount"], 1, 3)
        }
        Some("pointer_move" | "pointer_cancel") => {
            fields(i, &["action", "x", "y", "modifiers", "gestureId"])
                && point(i, "x", "y")
                && id(&i["gestureId"])
                && mods(i.get("modifiers"))
        }
        _ => false,
    }
}
pub(crate) fn valid(v: &Value) -> bool {
    if v["kind"] == "preview" {
        return fields(v, &["kind", "previousFrame"])
            && (v["previousFrame"].is_null() || id(&v["previousFrame"]));
    }
    if !id(&v["tabId"]) || !id(&v["documentId"]) {
        return false;
    }
    match v["kind"].as_str() {
        Some("viewport") => {
            fields(
                v,
                &["kind", "tabId", "documentId", "viewport", "presentation"],
            ) && v
                .get("presentation")
                .is_none_or(|s| words(s, &["native", "stream"]))
                && viewport(&v["viewport"])
        }
        Some("foreground" | "devtools") => fields(v, &["kind", "tabId", "documentId"]),
        Some("embed") => {
            fields(
                v,
                &[
                    "kind",
                    "tabId",
                    "documentId",
                    "computerId",
                    "ticket",
                    "takeover",
                ],
            ) && id(&v["computerId"])
                && v.get("ticket").is_none_or(id)
                && v.get("takeover").is_none_or(|b| b == true)
        }
        Some("context") => {
            fields(v, &["kind", "tabId", "documentId", "x", "y"]) && point(v, "x", "y")
        }
        Some("input") => {
            fields(
                v,
                &[
                    "kind",
                    "tabId",
                    "documentId",
                    "input",
                    "recipient",
                    "preview",
                ],
            ) && v.get("recipient").is_none_or(id)
                && v.get("preview").is_none_or(|p| {
                    fields(p, &["previousFrame"])
                        && p.get("previousFrame").is_some_and(|v| v.is_null() || id(v))
                })
                && input(&v["input"])
        }
        Some("clipboard") => {
            fields(v, &["kind", "tabId", "documentId", "command"])
                && match v["command"]["kind"].as_str() {
                    Some("read" | "copy") => fields(&v["command"], &["kind"]),
                    Some("paste") => {
                        fields(&v["command"], &["kind", "text"])
                            && v["command"]["text"]
                                .as_str()
                                .is_some_and(|s| s.encode_utf16().count() <= 8192)
                    }
                    _ => false,
                }
        }
        _ => false,
    }
}
pub(super) fn cursor(v: &Value) -> Option<&str> {
    let s = v.as_str()?;
    Some(
        if matches!(
            s,
            "default"
                | "none"
                | "context-menu"
                | "help"
                | "pointer"
                | "progress"
                | "wait"
                | "cell"
                | "crosshair"
                | "text"
                | "vertical-text"
                | "alias"
                | "copy"
                | "move"
                | "no-drop"
                | "not-allowed"
                | "grab"
                | "grabbing"
                | "all-scroll"
                | "col-resize"
                | "row-resize"
                | "n-resize"
                | "e-resize"
                | "s-resize"
                | "w-resize"
                | "ne-resize"
                | "nw-resize"
                | "se-resize"
                | "sw-resize"
                | "ew-resize"
                | "ns-resize"
                | "nesw-resize"
                | "nwse-resize"
                | "zoom-in"
                | "zoom-out"
        ) {
            s
        } else {
            "default"
        },
    )
}
pub(super) fn link(v: &Value) -> bool {
    v.is_null()
        || v.as_str().is_some_and(|s| {
            s.len() <= 2048
                && url::Url::parse(s).is_ok_and(|u| {
                    matches!(u.scheme(), "http" | "https")
                        && u.username().is_empty()
                        && u.password().is_none()
                })
        })
}
