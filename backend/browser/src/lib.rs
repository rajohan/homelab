pub mod diagnostics;
pub mod files;
pub mod page;

/// The server browsers that may run at once, for one account and on the host in all.
pub const SESSIONS: i64 = 3;
pub mod wire;

use url::Url;

/// Check address syntax and reject embedded credentials before applying site policy.
fn web_address(input: &str) -> Option<Url> {
    if input.len() > 2048
        || input
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return None;
    }
    let url = Url::parse(input).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    Some(url)
}

/// Parse an address within the network or exact origin granted to this browser session.
pub fn website(input: &str, scope: &str) -> Option<Url> {
    let url = web_address(input)?;
    let host = url.host_str()?.trim_end_matches('.');
    let broad = matches!(scope, "connected-web" | "internet-web");
    let suffixes = [
        "localhost",
        "local",
        "internal",
        "lan",
        "home",
        "onion",
        "home.arpa",
        "home.rajohan.no",
    ];
    if scope == "public-web" {
        if url.port().is_some()
            || !host.contains('.')
            || host.contains(':')
            || host.bytes().all(|c| c == b'.' || c.is_ascii_digit())
            || suffixes.iter().any(|s| {
                host == *s
                    || host
                        .strip_suffix(s)
                        .is_some_and(|prefix| prefix.ends_with('.'))
            })
        {
            return None;
        }
    } else if !broad && url.origin().ascii_serialization() != scope {
        return None;
    }
    Some(url)
}

/// Standard CSS pointers that may cross the renderer boundary.
pub const CURSORS: &[&str] = &[
    "default",
    "none",
    "context-menu",
    "help",
    "pointer",
    "progress",
    "wait",
    "cell",
    "crosshair",
    "text",
    "vertical-text",
    "alias",
    "copy",
    "move",
    "no-drop",
    "not-allowed",
    "grab",
    "grabbing",
    "all-scroll",
    "col-resize",
    "row-resize",
    "n-resize",
    "e-resize",
    "s-resize",
    "w-resize",
    "ne-resize",
    "nw-resize",
    "se-resize",
    "sw-resize",
    "ew-resize",
    "ns-resize",
    "nesw-resize",
    "nwse-resize",
    "zoom-in",
    "zoom-out",
];
pub fn cursor_keyword(s: &str) -> &str {
    if CURSORS.contains(&s) { s } else { "default" }
}

/// Fixed DOM operations evaluated only in an isolated world of the selected tab.
pub mod renderer {
    pub const INPUT: &str =
        include_str!("../../../packages/contracts/src/browser/applyObservedInput.js.txt");
    pub const FILE_GESTURE: &str = include_str!(
        "../../../packages/contracts/src/browser/sampleBrowserFileGesture.js.txt"
    );
    pub const FILE_INPUT: &str = include_str!(
        "../../../packages/contracts/src/browser/checkBrowserFileInput.js.txt"
    );
    pub const FILE_LINK: &str = include_str!(
        "../../../packages/contracts/src/browser/fetchBrowserFileLink.js.txt"
    );
}
