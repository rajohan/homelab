use super::*;
pub(super) fn invalid() -> Error {
    Error::bad("Invalid desktop browser view request.")
}
pub(super) fn id(value: &Value) -> bool {
    value
        .as_str()
        .and_then(|s| Uuid::parse_str(s).ok())
        .is_some()
}
pub(super) fn viewport(v: &Value) -> bool {
    homelab_browser::wire::viewer::Viewport::deserialize(v).is_ok_and(|v| v.valid())
}
pub(super) fn input(v: &Value) -> bool {
    homelab_browser::wire::viewer::Input::deserialize(v).is_ok_and(|v| v.valid())
}
pub(crate) fn valid(v: &Value) -> bool {
    homelab_browser::wire::viewer::Request::deserialize(v).is_ok_and(|v| v.valid())
}
pub(super) fn cursor(v: &Value) -> Option<&str> {
    v.as_str().map(homelab_browser::cursor_keyword)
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
