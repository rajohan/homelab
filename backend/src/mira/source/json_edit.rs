//! Change selected JSON members while leaving unrelated manifest and package bytes intact.
use crate::Error;
use serde::Serialize;
use serde_json::{ser::PrettyFormatter, value::RawValue};
use std::{collections::BTreeMap, ops::Range};

pub(super) fn members(value: &str) -> Result<BTreeMap<String, &RawValue>, Error> {
    Ok(serde_json::from_str(value)?)
}

pub(super) fn member<'a>(value: &'a str, key: &str) -> Result<&'a str, Error> {
    members(value)?
        .get(key)
        .map(|v| v.get())
        .ok_or_else(invalid)
}

fn invalid() -> Error {
    Error::bad("The selected repository document has an unexpected structure.")
}

pub(super) struct Document<'a> {
    original: &'a str,
    edits: Vec<(Range<usize>, String)>,
}

impl<'a> Document<'a> {
    pub fn new(original: &'a str) -> Self {
        Self {
            original,
            edits: vec![],
        }
    }

    /// The raw value is borrowed directly from a deserializer over this document.
    pub fn set(
        &mut self,
        old: &'a RawValue,
        value: &impl Serialize,
    ) -> Result<(), Error> {
        let old = old.get();
        let start = (old.as_ptr() as usize)
            .checked_sub(self.original.as_ptr() as usize)
            .ok_or_else(invalid)?;
        let range = start..start.checked_add(old.len()).ok_or_else(invalid)?;
        if self.original.get(range.clone()) != Some(old) {
            return Err(invalid());
        }
        let line = self.original[..start]
            .rsplit('\n')
            .next()
            .unwrap_or_default();
        let indent = &line[..line
            .bytes()
            .take_while(|b| matches!(b, b' ' | b'\t'))
            .count()];
        let mut bytes = vec![];
        let mut serializer = serde_json::Serializer::with_formatter(
            &mut bytes,
            PrettyFormatter::with_indent(b"    "),
        );
        value.serialize(&mut serializer)?;
        let text = String::from_utf8(bytes)
            .map_err(|_| invalid())?
            .replace('\n', &format!("\n{indent}"));
        if old != text {
            self.edits.push((range, text));
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<String, Error> {
        self.edits.sort_by_key(|(range, _)| range.start);
        let mut result = String::new();
        let mut previous = 0;
        for (range, replacement) in self.edits {
            result.push_str(
                self.original
                    .get(previous..range.start)
                    .ok_or_else(invalid)?,
            );
            result.push_str(&replacement);
            previous = range.end;
        }
        result.push_str(&self.original[previous..]);
        Ok(result)
    }
}
