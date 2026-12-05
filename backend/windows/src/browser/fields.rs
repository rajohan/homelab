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
#[serde(
    tag = "action",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Edit {
    Type {
        observation_id: Uuid,
        #[serde(rename = "ref")]
        reference: String,
        text: String,
        replace: bool,
    },
    Key {
        observation_id: Uuid,
        #[serde(rename = "ref")]
        reference: String,
        key: String,
        #[serde(default)]
        modifiers: Vec<String>,
    },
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

    pub(super) fn apply(
        self,
        page: &Page,
        args: &Value,
        version: u64,
        allow_key: bool,
        current: impl Fn() -> bool,
    ) -> Result<Value> {
        let (id, reference, mode, value, flag) =
            match serde_json::from_value::<Edit>(args.clone())? {
                Edit::Type {
                    observation_id,
                    reference,
                    text,
                    replace,
                } if text.encode_utf16().count() <= 4000 && !text.contains('\0') => {
                    (observation_id, reference, "type", text, replace)
                }
                Edit::Key {
                    observation_id,
                    reference,
                    key,
                    modifiers,
                } if allow_key
                    && (modifiers.is_empty() || modifiers == ["shift"])
                    && matches!(
                        key.as_str(),
                        "BackSpace"
                            | "Delete"
                            | "Left"
                            | "Right"
                            | "Home"
                            | "End"
                            | "Tab"
                            | "Return"
                    ) =>
                {
                    (observation_id, reference, "key", key, !modifiers.is_empty())
                }
                _ => return Err(INVALID.into()),
            };
        if id != self.observation
            || version != self.version
            || page.id != self.tab
            || page.source()? != self.source
        {
            return Err(INVALID.into());
        }
        let (prefix, index) = reference.split_once(':').ok_or(INVALID)?;
        let index: usize = index.parse()?;
        if prefix != format!("f{}", self.generation)
            || index >= self.count
            || reference != format!("{prefix}:{index}")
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
                "arguments":[{"value":self.observation},{"value":mode},{"value":index},{"value":value},{"value":flag}],"returnByValue":true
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
