use super::{
    page::{Page, Result},
    readable, runtime,
};
use serde_json::{Value, json};
use std::time::Instant;
use uuid::Uuid;

const UNAVAILABLE: &str = "The observed document can no longer scroll in that direction.";
// This fixed operation moves only the top-level document scrollport. It does not deliver wheel or key events.
const DOCUMENT: &str = r#"function(expected, direction) {
    if (window !== top || location.href !== expected) return null;
    const root = document.scrollingElement;
    if (!root || [root, document.body].some(el =>
        el && ["clip","hidden"].includes(getComputedStyle(el).overflowY))) return null;
    const height = Math.min(innerHeight, root.clientHeight);
    if (!(height > 0)) return null;
    const directions = [];
    if (root.scrollTop > 0.5) directions.push("up");
    if (root.scrollTop + root.clientHeight < root.scrollHeight - 0.5) directions.push("down");
    if (direction === null) return directions;
    if (!directions.includes(direction)) return false;
    const before = root.scrollTop;
    root.scrollBy({top:direction === "up" ? -height : height, behavior:"instant"});
    return direction === "up" ? root.scrollTop < before : root.scrollTop > before;
}"#;

pub(super) struct Scroll {
    observation: Uuid,
    tab: Uuid,
    document: Uuid,
    source: String,
    context: i64,
    version: u64,
    until: Instant,
    directions: Vec<String>,
}
impl Scroll {
    pub(super) fn observe(
        page: &Page,
        result: &mut Value,
        version: u64,
        until: Instant,
        current: &impl Fn() -> bool,
    ) -> Result<Option<Self>> {
        let source = page.source()?;
        let document = page.document.get();
        let context =
            readable::world(page, &source, "homelab-document-scroll", until, current)?;
        let mut scroll = Self {
            observation: runtime::guid(&result["observationId"])?,
            tab: page.id,
            document,
            source,
            context,
            version,
            until,
            directions: Vec::new(),
        };
        let available = scroll.call(page, None, current)?;
        if available.is_null() {
            return Ok(None);
        }
        let directions: Vec<String> = serde_json::from_value(available)?;
        if directions.is_empty() {
            return Ok(None);
        }
        if directions.len() > 2 || !directions.iter().all(|d| d == "up" || d == "down") {
            return Err(UNAVAILABLE.into());
        }
        result["pageScroll"] = json!(directions);
        scroll.directions = directions;
        Ok(Some(scroll))
    }
    pub(super) fn apply(
        self,
        page: &Page,
        input: &Value,
        version: u64,
        current: &impl Fn() -> bool,
    ) -> Result<Value> {
        let direction = input["direction"].as_str().ok_or(UNAVAILABLE)?;
        if self.version != version
            || input
                != &json!({"action":"scroll","observationId":self.observation,"direction":direction})
            || !self.directions.iter().any(|d| d == direction)
            || self.call(page, Some(direction), current)? != true
        {
            return Err(UNAVAILABLE.into());
        }
        Ok(json!({"effect":"unverified"}))
    }
    fn call(
        &self,
        page: &Page,
        direction: Option<&str>,
        current: &impl Fn() -> bool,
    ) -> Result<Value> {
        let valid = || {
            current()
                && page.id == self.tab
                && page.document.get() == self.document
                && page.loaded.get()
                && Instant::now() < self.until
        };
        if !valid() || page.source()? != self.source {
            return Err(UNAVAILABLE.into());
        }
        let reply = readable::call(
            page,
            "Runtime.callFunctionOn",
            json!({"executionContextId":self.context,"functionDeclaration":DOCUMENT,
            "arguments":[{"value":self.source},{"value":direction}],"returnByValue":true}),
            self.until,
            &valid,
        )?;
        if !valid()
            || page.source()? != self.source
            || reply.get("exceptionDetails").is_some()
        {
            return Err(UNAVAILABLE.into());
        }
        Ok(reply["result"]["value"].clone())
    }
}
