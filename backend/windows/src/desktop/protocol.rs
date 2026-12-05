//! The dashboard is the only WebView document allowed to invoke local operations.
use url::Url;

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
pub use homelab_browser::wire::desktop::{Action, Geometry, Request};

pub fn request(source: &str, current: &str, json: &str) -> Option<Request> {
    if json.len() > 4096 || !dashboard(source) || !dashboard(current) {
        return None;
    }
    serde_json::from_str::<Request>(json)
        .ok()
        .filter(Request::valid)
}
