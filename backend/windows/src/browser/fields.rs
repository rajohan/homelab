//! Fill a single ordinary HTML field from a fresh observation of the selected tab.
use super::{
    page::{Page, Result},
    readable, runtime,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use uuid::Uuid;

const RENDERER: &str = include_str!("formFields.js.txt");
const INVALID: &str = "The observed form field is no longer available.";

pub(super) struct Fields {
    observation: Uuid,
    tab: Uuid,
    document: Uuid,
    source: String,
    version: u64,
    until: Instant,
    context: i64,
    generation: u64,
    count: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Edit {
    observation_id: Uuid,
    action: String,
    #[serde(rename = "ref")]
    reference: String,
    text: String,
    replace: bool,
}

impl Fields {
    pub(super) fn observe(
        page: &Page,
        preview: &mut Value,
        version: u64,
        generation: u64,
        deadline: Instant,
        current: &impl Fn() -> bool,
    ) -> Result<Option<Self>> {
        let source = page.source()?;
        let doc = page.document.get();
        if !page.loaded.get() || !runtime::website(&source) {
            return Ok(None);
        }
        let read_until = deadline.min(Instant::now() + Duration::from_millis(1800));
        let observation = runtime::guid(&preview["observationId"])?;
        let context = readable::world(
            page,
            &source,
            "homelab-ordinary-form-fields",
            read_until,
            current,
        )?;
        let args = json!([{"value":observation},{"value":"observe"}]);
        let result = readable::call(
            page,
            "Runtime.callFunctionOn",
            json!({"executionContextId":context,"functionDeclaration":RENDERER,"arguments":args,"returnByValue":true}),
            read_until,
            current,
        )?;
        let rows = result["result"]["value"]
            .as_array()
            .filter(|v| v.len() <= 100)
            .ok_or(INVALID)?;
        if rows.is_empty() {
            return Ok(None);
        }
        let mut fields = Vec::with_capacity(rows.len());
        for (i, row) in rows.iter().enumerate() {
            let label = row
                .as_str()
                .filter(|s| {
                    !s.trim().is_empty()
                        && s.encode_utf16().count() <= 120
                        && !s.chars().any(char::is_control)
                })
                .ok_or(INVALID)?;
            fields.push(json!({"ref":format!("f{generation}:{i}"),"label":label}));
        }
        if page.document.get() != doc || page.source()? != source || !current() {
            return Err(INVALID.into());
        }
        preview["fillFields"] = fields.into();
        Ok(Some(Self {
            observation,
            tab: page.id,
            document: doc,
            source,
            version,
            until: deadline,
            context,
            generation,
            count: rows.len(),
        }))
    }

    pub(super) fn fill(
        self,
        page: &Page,
        args: &Value,
        version: u64,
        current: impl Fn() -> bool,
    ) -> Result<Value> {
        let input: Edit = serde_json::from_value(args.clone())?;
        if input.action != "type"
            || input.observation_id != self.observation
            || input.text.encode_utf16().count() > 4000
            || input.text.contains('\0')
            || self.version != version
            || page.id != self.tab
            || page.source()? != self.source
        {
            return Err(INVALID.into());
        }
        let (prefix, index) = input.reference.split_once(':').ok_or(INVALID)?;
        let index: usize = index.parse()?;
        if prefix != format!("f{}", self.generation)
            || index >= self.count
            || input.reference != format!("{prefix}:{index}")
        {
            return Err(INVALID.into());
        }
        let valid = || {
            current()
                && Instant::now() < self.until
                && page.loaded.get()
                && page.document.get() == self.document
        };
        if !valid() {
            return Err(INVALID.into());
        }
        let result = readable::call(
            page,
            "Runtime.callFunctionOn",
            json!({
                "executionContextId":self.context, "functionDeclaration":RENDERER,
                "arguments":[{"value":self.observation},{"value":"type"},{"value":index},{"value":input.text},{"value":input.replace}],"returnByValue":true
            }),
            self.until,
            &valid,
        )?;
        if result["result"]["value"] != true || !valid() || page.source()? != self.source
        {
            return Err(INVALID.into());
        }
        Ok(json!({"effect":"unverified"}))
    }
}
