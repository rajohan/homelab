//! One input observation of the exact website the operator handed back to this chat.
use super::{
    page::{Page, Result},
    preview::Reader,
    readable, runtime,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use uuid::Uuid;

const LOST: &str = "The observed browser page changed. Observe it again.";
const SCRIPT: &str = concat!(
    "function(...args){return (",
    include_str!("pageControls.js.txt"),
    ")(",
    include_str!("formFields.js.txt"),
    ",",
    include_str!("cardDrag.js.txt"),
    ", ...args);}"
);

pub(super) fn site(page: &Page) -> Option<String> {
    let source = page.source().ok()?;
    let url = url::Url::parse(&source).ok()?;
    (page.loaded.get() && url.scheme() == "https" && runtime::website(&source))
        .then(|| url.origin().ascii_serialization())
}

pub(super) enum Applied {
    Input,
    Follow { target: url::Url, new_tab: bool },
}
pub(super) struct Controls {
    tab: Uuid,
    document: Uuid,
    observation: Uuid,
    version: u64,
    context: i64,
    until: Instant,
    source: String,
    origin: String,
    generation: u64,
    count: usize,
    width: u32,
    height: u32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    role: String,
    label: String,
}

impl Controls {
    pub(super) fn observe(
        page: &Page,
        frame: &mut Value,
        origin: &str,
        version: u64,
        generation: u64,
        until: Instant,
        current: &impl Fn() -> bool,
    ) -> Result<Self> {
        if site(page).as_deref() != Some(origin) {
            return Err(LOST.into());
        }
        let source = page.source()?;
        let mut binding = Self {
            tab: page.id,
            document: page.document.get(),
            observation: runtime::guid(&frame["observationId"])?,
            version,
            context: readable::world(
                page,
                &source,
                "homelab-observed-page-controls",
                until,
                current,
            )?,
            until,
            source,
            origin: origin.to_owned(),
            generation,
            count: 0,
            width: 0,
            height: 0,
        };
        let targets: Vec<Target> = serde_json::from_value(binding.call(
            page,
            "observe",
            Value::Null,
            current,
        )?)?;
        if targets.len() > 100 {
            return Err(LOST.into());
        }
        binding.count = targets.len();
        let (width, height, image) =
            Reader::observation(page, &|| binding.live(page, current))?;
        if binding.call(page, "check", Value::Null, current)? != true {
            return Err(LOST.into());
        }
        let mut refs = Vec::new();
        for (index, target) in targets.into_iter().enumerate() {
            if target.label.is_empty()
                || matches!(target.role.as_str(), "draggable" | "slider")
            {
                continue;
            }
            refs.push(json!({"ref":format!("e{generation}:{index}"),"role":target.role,"label":target.label,"actions":["click"]}));
        }
        frame.as_object_mut().ok_or(LOST)?.remove("representation");
        frame["refs"] = refs.into();
        frame["width"] = width.into();
        frame["height"] = height.into();
        frame["content"] = image;
        binding.width = width;
        binding.height = height;
        Ok(binding)
    }
    fn live(&self, page: &Page, current: &impl Fn() -> bool) -> bool {
        current()
            && Instant::now() < self.until
            && page.id == self.tab
            && page.document.get() == self.document
            && page.loaded.get()
            && page.source().ok().as_ref() == Some(&self.source)
    }
    fn call(
        &self,
        page: &Page,
        op: &str,
        args: Value,
        current: &impl Fn() -> bool,
    ) -> Result<Value> {
        if !self.live(page, current) {
            return Err(LOST.into());
        }
        // A successfully submitted form can change document while its JS receipt is
        // returning. Its isolated world already checked the binding before activation.
        let live = || {
            current()
                && Instant::now() < self.until
                && (matches!(op, "ref" | "point") || self.live(page, current))
        };
        let result = readable::call(
            page,
            "Runtime.callFunctionOn",
            json!({"executionContextId":self.context,"functionDeclaration":SCRIPT,"arguments":[{"value":self.origin},{"value":self.observation},{"value":op},{"value":args}],"returnByValue":true}),
            self.until,
            &live,
        )?;
        if result.get("exceptionDetails").is_some() || !live() {
            return Err(LOST.into());
        }
        Ok(result["result"]["value"].clone())
    }
    pub(super) fn check(
        &self,
        page: &Page,
        req: &Value,
        version: u64,
        current: &impl Fn() -> bool,
    ) -> Result<()> {
        if version != self.version
            || runtime::guid(&req["observationId"])? != self.observation
            || self.call(page, "check", Value::Null, current)? != true
        {
            return Err(LOST.into());
        }
        Ok(())
    }
    fn drag(
        &self,
        page: &Page,
        input: Value,
        current: &impl Fn() -> bool,
    ) -> Result<Value> {
        let apply = || {
            let start = self.call(page, "drag", input, current)?;
            if start != json!({"drag":true}) {
                return Ok(start);
            }
            let moving = Instant::now() + Duration::from_millis(1000);
            loop {
                let over = self.call(page, "dragover", Value::Null, current)?;
                if over == true {
                    break;
                }
                if over != "pending" || Instant::now() >= moving {
                    return Err(LOST.into());
                }
                std::thread::sleep(Duration::from_millis(16));
            }
            let end = self.call(page, "drop", Value::Null, current)?;
            if end.is_null() {
                return Err(LOST.into());
            }
            if end != json!({"verifyMove":true}) {
                return Ok(end);
            }
            let until = Instant::now() + Duration::from_millis(350);
            while Instant::now() < until {
                if self.call(page, "moved", Value::Null, current)? == true {
                    return Ok(true.into());
                }
                std::thread::sleep(Duration::from_millis(8));
            }
            Err("Could not verify the observed card moved to the selected column.".into())
        };
        let result = apply();
        if result.is_err() {
            // Revocation permits cleanup of the drag on this exact card. This
            // closure can only cancel it in its original world, never release it.
            let _ = readable::call(
                page,
                "Runtime.callFunctionOn",
                json!({"executionContextId":self.context,"functionDeclaration":"function(id){const d=globalThis.homelabCardDrag;if(d?.observation===id)d.cancel()}","arguments":[{"value":self.observation}]}),
                Instant::now() + Duration::from_millis(180),
                &|| page.id == self.tab && page.document.get() == self.document,
            );
        }
        result
    }
    pub(super) fn apply(
        self,
        page: &Page,
        req: &Value,
        version: u64,
        current: &impl Fn() -> bool,
    ) -> Result<(Applied, Option<(f64, f64)>)> {
        self.check(page, req, version, current)?;
        let mut input = req.clone();
        let obj = input.as_object_mut().ok_or(LOST)?;
        obj.remove("observationId");
        let kind = obj.remove("action").ok_or(LOST)?;
        let op = match kind.as_str() {
            Some("click") if obj.len() == 1 => {
                let r = obj.remove("ref").ok_or(LOST)?;
                let (g, i) = r.as_str().and_then(|r| r.split_once(':')).ok_or(LOST)?;
                let i: usize = i.parse()?;
                if g != format!("e{}", self.generation)
                    || r != format!("{g}:{i}")
                    || i >= self.count
                {
                    return Err(LOST.into());
                }
                obj.insert("index".into(), i.into());
                "ref"
            }
            Some("click_at")
                if obj.remove("button").is_none_or(|v| v == "left")
                    && obj.remove("count").is_none_or(|v| v == 1)
                    && obj.len() == 2 =>
            {
                "point"
            }
            Some("drag") if obj.len() == 4 => "drag",
            Some("scroll")
                if obj.len() == 4
                    && ["deltaX", "deltaY"].iter().all(|k| {
                        obj.get(*k)
                            .and_then(Value::as_i64)
                            .is_some_and(|n| (-2400..=2400).contains(&n))
                    }) =>
            {
                "scroll"
            }
            _ => return Err(LOST.into()),
        };
        if op != "ref" {
            for (x, y) in if op == "drag" {
                &[("x", "y"), ("toX", "toY")][..]
            } else {
                &[("x", "y")][..]
            } {
                let px = obj
                    .get(*x)
                    .and_then(Value::as_u64)
                    .filter(|v| *v < u64::from(self.width))
                    .ok_or(LOST)?;
                let py = obj
                    .get(*y)
                    .and_then(Value::as_u64)
                    .filter(|v| *v < u64::from(self.height))
                    .ok_or(LOST)?;
                obj.insert((*x).into(), json!(px as f64 / f64::from(self.width)));
                obj.insert((*y).into(), json!(py as f64 / f64::from(self.height)));
            }
        }
        // Where the action lands, as fractions of the page. An element names its own point.
        let aim = |x: &str, y: &str, from: &Value| {
            Some((from[x].as_f64()?, from[y].as_f64()?))
                .filter(|(x, y)| (0.0..=1.0).contains(x) && (0.0..=1.0).contains(y))
        };
        let aimed = match op {
            "ref" => None,
            "drag" => aim("toX", "toY", &input),
            _ => aim("x", "y", &input),
        };
        let result = if op == "drag" {
            self.drag(page, input, current)?
        } else {
            self.call(page, op, input, current)?
        };
        if let Some(raw) = result["url"].as_str().filter(|s| runtime::website(s)) {
            let target = url::Url::parse(raw)?;
            if !self.live(page, current) {
                return Err(LOST.into());
            }
            Ok((
                Applied::Follow {
                    target,
                    new_tab: result["newTab"].as_bool().ok_or(LOST)?,
                },
                aimed.or_else(|| aim("x", "y", &result["at"])),
            ))
        } else if result == true || result["at"].is_object() {
            Ok((
                Applied::Input,
                aimed.or_else(|| aim("x", "y", &result["at"])),
            ))
        } else {
            Err(LOST.into())
        }
    }
}
