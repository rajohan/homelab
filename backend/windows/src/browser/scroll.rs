use super::{
    page::{Page, Result},
    readable, runtime,
};
use serde_json::{Value, json};
use std::time::Instant;
use uuid::Uuid;

const UNAVAILABLE: &str = "The observed document can no longer scroll in that direction.";
const DOCUMENT: &str = include_str!("scrollPage.js.txt");

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Observed {
    directions: Vec<String>,
    passages: Option<Vec<String>>,
}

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
    ) -> Result<(Option<Self>, Option<readable::Passages>)> {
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
            return Ok((None, None));
        }
        let Observed {
            directions,
            passages,
        } = serde_json::from_value(available)?;
        if !matches!(directions.as_slice(), [d] if d == "up" || d == "down")
            && !matches!(directions.as_slice(), [u, d] if u == "up" && d == "down")
            || passages.as_ref().is_some_and(|p| {
                p.len() > 128
                    || p.iter().map(|s| s.encode_utf16().count()).sum::<usize>() > 12_000
            })
        {
            return Err(UNAVAILABLE.into());
        }
        // An observed pane stays scoped even when its text nodes change before binding.
        let passages = passages
            .map(|texts| scroll.bind_text(page, texts, current).unwrap_or_default());
        result["pageScroll"] = json!(directions);
        scroll.directions = directions;
        Ok((Some(scroll), passages))
    }
    /// Match each on-screen slice to its actual StaticText node in the filtered accessibility tree.
    fn bind_text(
        &self,
        page: &Page,
        texts: Vec<String>,
        current: &impl Fn() -> bool,
    ) -> Result<readable::Passages> {
        let mut passages = readable::Passages::new();
        if texts.is_empty() {
            return Ok(passages);
        }
        const GROUP: &str = "homelab-reading-nodes";
        let until = self
            .until
            .min(Instant::now() + std::time::Duration::from_millis(1_500));
        let call = |method, args| readable::call(page, method, args, until, current);
        let release = || call("Runtime.releaseObjectGroup", json!({"objectGroup":GROUP}));
        release()?;
        let bind = (|| -> Result<()> {
            let array = call(
                "Runtime.callFunctionOn",
                json!({"executionContextId":self.context,
                "functionDeclaration":"function(id){const r=globalThis.homelabPageScroll; if(r?.observation!==id)return []; const nodes=r.nodes;delete r.nodes;return nodes;}",
                "arguments":[{"value":self.observation}],"objectGroup":GROUP}),
            )?;
            let array = array["result"]["objectId"].as_str().ok_or(UNAVAILABLE)?;
            let entries = call(
                "Runtime.getProperties",
                json!({"objectId":array,"ownProperties":true}),
            )?;
            for entry in entries["result"].as_array().ok_or(UNAVAILABLE)? {
                let Some(index) =
                    entry["name"].as_str().and_then(|n| n.parse::<usize>().ok())
                else {
                    continue;
                };
                let text = texts.get(index).ok_or(UNAVAILABLE)?;
                let object = entry["value"]["objectId"].as_str().ok_or(UNAVAILABLE)?;
                let ax = call(
                    "Accessibility.getPartialAXTree",
                    json!({"objectId":object,"fetchRelatives":false}),
                )?;
                if let Some(node) = ax["nodes"].as_array().and_then(|nodes| nodes.first())
                    && node["role"]["value"] == "StaticText"
                    && let Some(id) = node["backendDOMNodeId"].as_i64()
                {
                    passages.insert(id, text.clone());
                }
            }
            Ok(())
        })();
        let released = release();
        bind?;
        released?;
        Ok(passages)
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
            "arguments":[{"value":self.source},{"value":self.observation},{"value":direction}],"returnByValue":true}),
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
