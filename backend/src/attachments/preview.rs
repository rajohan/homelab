use super::{LIMIT, Metadata};
use crate::Error;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    sync::LazyLock,
};

#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub(crate) struct Text {
    pub text: String,
    pub truncated: bool,
}
fn failed() -> Error {
    Error::bad("The document could not be read within the document limits.")
}
fn prefix(text: &str, maximum: usize) -> (&str, bool) {
    let mut n = 0;
    for (i, ch) in text.char_indices() {
        n += ch.len_utf16();
        if n > maximum {
            return (&text[..i], true);
        }
    }
    (text, false)
}

/// Extract in a confined helper child; closing the request also kills the child.
pub(crate) async fn pdf(bytes: &[u8]) -> Result<Text, Error> {
    let result = super::helper::run(&["pdf-text"], bytes, 2_000_000)
        .await
        .map_err(|_| failed())?
        .ok_or_else(failed)?;
    serde_json::from_slice(&result).map_err(|_| failed())
}

/// Stdin/stdout helper, run before the async server starts, with bounded memory and document size.
pub(crate) fn extract() -> Result<(), Box<dyn std::error::Error>> {
    super::helper::confine()?;
    let mut bytes = Vec::new();
    std::io::stdin()
        .lock()
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > LIMIT {
        return Err("Document exceeds input limit.".into());
    }
    let doc = lopdf::Document::load_mem_with_options(
        &bytes,
        lopdf::LoadOptions::with_max_decompressed_size(32 * 1024 * 1024),
    )
    .map_err(|_| "Invalid document.")?;
    let pages = doc.get_pages();
    if pages.is_empty() {
        return Err("Missing document pages.".into());
    }
    let mut result = Text {
        text: String::new(),
        truncated: pages.len() > 100,
    };
    let mut remaining = 256_000;
    for number in pages.keys().take(100) {
        let page = format!(
            "\n[Page {number}]\n{}",
            doc.extract_text(&[*number])
                .map_err(|_| "Invalid page contents.")?
        );
        let (part, shortened) = prefix(&page, remaining);
        result.text.push_str(part);
        remaining -= part.encode_utf16().count();
        if shortened || remaining == 0 {
            result.truncated = true;
            break;
        }
    }
    serde_json::to_writer(std::io::stdout().lock(), &result)?;
    std::io::stdout().flush()?;
    Ok(())
}

fn formatted_json(input: &str) -> Option<String> {
    if input.len() > 4_194_304
        || input.encode_utf16().count() > 1_048_576
        || serde_json::from_str::<serde::de::IgnoredAny>(input).is_err()
    {
        return None;
    }
    // Preserve exact tokens, including large integers, original escapes and negative zero.
    static TOKENS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#""(?:\\.|[^"\\])*"|[{}\[\],:]|[^\s{}\[\],:]+"#)
            .expect("JSON token pattern")
    });
    let mut output = String::new();
    let mut depth: usize = 0;
    let mut previous = "";
    for token in TOKENS.find_iter(input).map(|m| m.as_str()) {
        if matches!(token, "}" | "]") {
            depth = depth.saturating_sub(1);
            if !matches!(previous, "{" | "[") {
                output.push('\n');
                output.push_str(&"  ".repeat(depth.min(16)));
            }
        } else if matches!(previous, "{" | "[") {
            output.push('\n');
            output.push_str(&"  ".repeat(depth.min(16)));
        }
        output.push_str(token);
        match token {
            "," => {
                output.push('\n');
                output.push_str(&"  ".repeat(depth.min(16)));
            }
            ":" => output.push(' '),
            "{" | "[" => depth += 1,
            _ => (),
        }
        if output.len() > 256_004 {
            break;
        }
        previous = token;
    }
    Some(output)
}

pub(crate) async fn text(file: &Metadata, body: &[u8]) -> Result<Text, Error> {
    if file.media_type.starts_with("image/") {
        return Err(Error::bad("Use the image preview for this file."));
    }
    let document = if file.media_type == "application/pdf" {
        pdf(body).await?
    } else {
        let raw = std::str::from_utf8(body)
            .map_err(|_| failed())?
            .trim_start_matches('\u{feff}');
        let text = if file
            .name
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("json"))
            || file.media_type == "application/json"
            || file.media_type.ends_with("+json")
        {
            formatted_json(raw).unwrap_or_else(|| raw.to_owned())
        } else {
            raw.to_owned()
        };
        Text {
            text,
            truncated: false,
        }
    };
    let (text, shortened) = prefix(&document.text, 64_000);
    Ok(Text {
        text: text.to_string(),
        truncated: shortened || document.truncated,
    })
}
