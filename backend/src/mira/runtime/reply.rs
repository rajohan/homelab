use crate::Error;
use chrono::{SecondsFormat, Utc};
use serde_json::{Value, json};

struct Part {
    provider_id: String,
    id: uuid::Uuid,
    text: String,
    created: String,
    complete: bool,
    commentary: bool,
}
#[derive(Default)]
pub(in crate::mira) struct Reply {
    parts: Vec<Part>,
    characters: usize,
    pub dirty: bool,
}
impl Reply {
    pub(in crate::mira) fn update(
        &mut self,
        id: &str,
        text: &str,
        completed: bool,
    ) -> Result<(), Error> {
        if id.is_empty() || id.len() > 256 {
            return Err(Error::bad(
                "The provider sent an invalid message identifier.",
            ));
        }
        let index = if let Some(i) = self.parts.iter().position(|p| p.provider_id == id) {
            i
        } else {
            if self.parts.len() >= 1024 {
                return Err(Error::precondition("The reply has too many message parts."));
            }
            self.parts.push(Part {
                provider_id: id.into(),
                id: uuid::Uuid::now_v7(),
                text: String::new(),
                created: Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
                complete: false,
                commentary: false,
            });
            self.parts.len() - 1
        };
        let separators = self.parts.len().saturating_sub(1) * 2;
        let part = &mut self.parts[index];
        if part.complete {
            return Ok(());
        }
        let replaced = if completed {
            part.text.encode_utf16().count()
        } else {
            0
        };
        let total =
            self.characters.saturating_sub(replaced) + text.encode_utf16().count();
        if total + separators > 256_000 {
            return Err(Error::precondition("The reply exceeds the supported size."));
        }
        self.characters = total;
        if completed {
            part.text.clear()
        }
        part.text.push_str(text);
        part.complete = completed;
        self.dirty = true;
        Ok(())
    }
    pub(in crate::mira) fn mark_commentary(&mut self, id: &str) {
        if let Some(part) = self.parts.iter_mut().find(|p| p.provider_id == id) {
            part.commentary = true
        }
    }
    pub(in crate::mira) fn published_text(&self) -> String {
        self.parts
            .iter()
            .filter(|p| p.complete && !p.commentary)
            .map(|p| p.text.as_str())
            .collect::<Vec<_>>()
            .join("\n\n")
    }
    pub(in crate::mira) fn snapshot(&self) -> (String, Value) {
        let mut offset = 0;
        let mut output = String::new();
        let mut parts = vec![];
        for p in &self.parts {
            if !parts.is_empty() {
                output.push_str("\n\n");
                offset += 2
            }
            let mut part = json!({"id":p.id,"offset":offset,"createdAt":p.created,"completed":p.complete});
            if p.commentary {
                // What the model said while working, as opposed to its answer.
                part["commentary"] = json!(true);
            }
            parts.push(part);
            output.push_str(&p.text);
            offset += p.text.chars().count();
        }
        (output, json!(parts))
    }
    pub(in crate::mira) fn parts_len(&self) -> usize {
        self.parts.len()
    }
    pub(in crate::mira) fn verified_from(&self, start: usize) -> bool {
        let current = &self.parts[start..];
        current.iter().any(|p| !p.text.trim().is_empty())
            && current.iter().all(|p| p.complete)
    }
}
