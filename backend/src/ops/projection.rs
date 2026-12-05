//! Optional projection for large operational reads. The dashboard gets its original response when omitted.
use crate::Error;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{self, Write};

const BUDGET: usize = 16_000;
const ROWS: usize = 50;
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    #[serde(default)]
    path: Vec<String>,
    #[serde(default)]
    offset: usize,
}
fn invalid() -> Error {
    Error::bad("Invalid resultPage path or offset.")
}
struct Limit(usize);
impl Write for Limit {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.0 = self
            .0
            .checked_sub(b.len())
            .ok_or(io::ErrorKind::FileTooLarge)?;
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn size(v: &Value, limit: usize) -> Option<usize> {
    let mut sink = Limit(limit);
    serde_json::to_writer(&mut sink, v).ok()?;
    Some(limit - sink.0)
}
#[derive(Serialize, JsonSchema)]
#[serde(untagged, rename_all_fields = "camelCase", deny_unknown_fields)]
enum Projected<'a> {
    Items {
        items: Vec<Value>,
        total: usize,
        next_offset: Option<usize>,
    },
    Text {
        text: &'a str,
        next_offset: Option<usize>,
    },
    Data {
        data: Value,
    },
    Fields {
        fields: Vec<&'a str>,
        next_offset: Option<usize>,
        message: &'static str,
    },
}

/// Alternative result only when the caller explicitly supplies resultPage.
pub(crate) fn output_schema() -> Value {
    crate::mcp::serialized_schema::<Projected>()
}

pub(super) fn schema() -> Value {
    json!({"type":"object","description":"Optional result page. Select nested fields or array indices with path, then continue with nextOffset. The source's own pagination remains available.","properties":{
           "path":{"type":"array","maxItems":12,"items":{"type":"string","maxLength":256}},
           "offset":{"type":"integer","minimum":0,"maximum":2097152}},"additionalProperties":false})
}
pub(super) fn options(op: &str, input: &mut Value) -> Result<Option<Page>, Error> {
    if !super::read_only(op) {
        return Ok(None);
    }
    let Some(value) = input.as_object_mut().and_then(|o| o.remove("resultPage")) else {
        return Ok(None);
    };
    let p: Page = serde_json::from_value(value)?;
    if p.path.len() > 12
        || p.path.iter().any(|s| s.encode_utf16().count() > 256)
        || p.offset > 2_097_152
    {
        return Err(invalid());
    }
    Ok(Some(p))
}
pub(crate) fn for_model(v: Value) -> Result<Value, Error> {
    if size(&v, 240_000).is_some() {
        return Ok(v);
    }
    Page::default().select(v)
}
impl Page {
    pub(super) fn select(self, mut value: Value) -> Result<Value, Error> {
        let mut current = &mut value;
        for key in &self.path {
            current = match current {
                Value::Array(a) => {
                    key.parse::<usize>().ok().and_then(|idx| a.get_mut(idx))
                }
                Value::Object(o) => o.get_mut(key),
                _ => None,
            }
            .ok_or_else(|| {
                Error::missing("This path is absent from the current result.")
            })?;
        }
        match current {
            Value::Array(a) => {
                let mut items = vec![];
                let mut used = 0;
                for (index, v) in a.iter_mut().enumerate().skip(self.offset).take(ROWS) {
                    let n = size(v, 12_000);
                    let row = if let Some(n) = n {
                        if used + n > BUDGET {
                            break;
                        }
                        used += n;
                        v.take()
                    } else {
                        let mut path = self.path.clone();
                        path.push(index.to_string());
                        let link = json!({"inspectPath":path});
                        let n = serde_json::to_vec(&link)?.len();
                        if used + n > BUDGET {
                            break;
                        }
                        used += n;
                        link
                    };
                    items.push(row);
                }
                let end = self.offset + items.len();
                Ok(json!(Projected::Items {
                    items,
                    total: a.len(),
                    next_offset: (end < a.len()).then_some(end)
                }))
            }
            Value::String(s) => {
                let p = crate::mira::TextPage::read(s, self.offset, 4096)
                    .ok_or_else(invalid)?;
                Ok(json!(Projected::Text {
                    text: p.text,
                    next_offset: p.next
                }))
            }
            Value::Object(_) => {
                if self.offset == 0 && size(current, BUDGET).is_some() {
                    return Ok(json!(Projected::Data {
                        data: current.take()
                    }));
                }
                let o = current.as_object().ok_or_else(invalid)?;
                let fields: Vec<_> = o
                    .keys()
                    .skip(self.offset)
                    .take(ROWS)
                    .map(String::as_str)
                    .collect();
                let end = self.offset + fields.len();
                Ok(json!(Projected::Fields {
                    fields,
                    next_offset: (end < o.len()).then_some(end),
                    message: "Select a field with resultPage.path."
                }))
            }
            _ if self.offset == 0 => Ok(json!(Projected::Data {
                data: current.take()
            })),
            _ => Err(invalid()),
        }
    }
}
