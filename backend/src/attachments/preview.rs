use super::{LIMIT, office};
use crate::{Error, mira::TextPage};
use hayro::hayro_interpret::kurbo::Affine;
use lopdf::{
    DEFAULT_MAX_DECOMPRESSED_SIZE, Document, Object, ObjectId,
    content::Content as PdfContent,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    sync::LazyLock,
};

#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Text {
    pub text: String,
    pub truncated: bool,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(untagged)]
pub(crate) enum Content {
    Text(Text),
    Document(office::Document),
}

fn failed() -> Error {
    Error::bad("The document could not be read within the document limits.")
}
/// Extract in a confined helper child. Dropping the request also kills the child.
pub(crate) async fn pdf(bytes: &[u8]) -> Result<Text, Error> {
    parse("pdf-text", bytes).await
}
pub(super) async fn parse<T: serde::de::DeserializeOwned>(
    mode: &'static str,
    bytes: &[u8],
) -> Result<T, Error> {
    static READERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    // Internal callers can also arrive with a complete file. Never queue
    // an unbounded number of those buffers behind the two child processes.
    let _permit = READERS.try_acquire().map_err(|_| {
        Error::precondition("The document reader is busy. Try again shortly.")
    })?;
    let result = super::helper::run(&[mode], &[bytes], 2_000_000)
        .await
        .map_err(|_| failed())?
        .ok_or_else(failed)?;
    serde_json::from_slice(&result).map_err(|_| failed())
}

/// Stdin/stdout helper, run before the async server starts, with bounded memory and document size.
pub(crate) fn extract(office: bool) -> Result<(), Box<dyn std::error::Error>> {
    super::helper::confine()?;
    let mut bytes = Vec::new();
    std::io::stdin()
        .lock()
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > LIMIT {
        return Err("Document exceeds input limit.".into());
    }
    if office {
        let document = office::extract(&bytes)?;
        serde_json::to_writer(std::io::stdout().lock(), &document)?;
        std::io::stdout().flush()?;
        return Ok(());
    }
    let doc = Document::load_mem_with_options(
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
    for (number, id) in pages.into_iter().take(100) {
        let mut page = format!("\n[Page {number}]\n");
        append_page(&doc, id, &mut page, remaining)
            .map_err(|_| "Invalid page contents.")?;
        let (part, shortened) = TextPage::prefix(&page, remaining);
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

// lopdf decodes the fonts, but its plain text helper joins lines positioned
// with Td, TD and Tm. Compare successive runs in text space so a rotated
// page, a change of font or a horizontal move need not split a word.
fn append_page(
    doc: &Document,
    id: ObjectId,
    text: &mut String,
    remaining: usize,
) -> lopdf::Result<()> {
    let mut fonts = BTreeMap::new();
    for (name, font) in doc.get_page_fonts(id)? {
        fonts.insert(
            name,
            font.get_font_encoding_with_limit(doc, DEFAULT_MAX_DECOMPRESSED_SIZE)?,
        );
    }
    let content = doc.get_page_content_with_limit(id, DEFAULT_MAX_DECOMPRESSED_SIZE)?;
    let mut font = None;
    let mut size = 0.0;
    let mut leading = 0.0;
    let mut line = Affine::IDENTITY;
    let mut previous: Option<(Affine, f64)> = None;
    let mut gap = false;
    // Three UTF-8 bytes per UTF-16 unit suffice before the exact prefix cut.
    let limit = remaining * 3;
    for op in PdfContent::decode_iter(&content) {
        let op = op?;
        let args = op.operands.as_slice();
        match (op.operator.as_str(), args) {
            ("BT", _) => line = Affine::IDENTITY,
            ("Tf", [name, points]) => {
                font = fonts.get(name.as_name()?);
                size = points.as_float_f64()?.abs();
            }
            ("TL", [value]) => leading = value.as_float_f64()?,
            ("Tm", [a, b, c, d, x, y]) => {
                line = Affine::new([
                    a.as_float_f64()?,
                    b.as_float_f64()?,
                    c.as_float_f64()?,
                    d.as_float_f64()?,
                    x.as_float_f64()?,
                    y.as_float_f64()?,
                ]);
            }
            ("Td" | "TD", [x, y]) => {
                let dy = y.as_float_f64()?;
                line *= Affine::translate((x.as_float_f64()?, dy));
                if op.operator == "TD" {
                    leading = -dy;
                }
            }
            ("ET" | "T*" | "'" | "\"", _) => {
                line *= Affine::translate((0.0, -leading));
                previous = None;
                if !text.ends_with('\n') {
                    text.push('\n');
                }
            }
            _ => {}
        }
        if text.len() > limit {
            break;
        }
        let Some(encoding) = font else { continue };
        let fragments = match (op.operator.as_str(), args) {
            ("Tj" | "'" | "\"", [.., value]) => std::slice::from_ref(value),
            ("TJ", [Object::Array(items)]) => items,
            _ => continue,
        };
        for item in fragments {
            match item {
                Object::String(bytes, _) if !bytes.is_empty() => {
                    if let Some((last, points)) = previous
                        && (last.inverse() * line).translation().y.abs() > points * 0.5
                        && !text.ends_with('\n')
                    {
                        text.push('\n');
                    }
                    if gap && !text.ends_with(char::is_whitespace) {
                        text.push(' ');
                    }
                    gap = false;
                    encoding.write_to_string(bytes, text)?;
                    previous = Some((line, size));
                }
                // A negative TJ adjustment advances the pen in thousandths of an em.
                offset if offset.as_float_f64().is_ok_and(|n| n < -100.0) => gap = true,
                _ => {}
            }
            if text.len() > limit {
                return Ok(());
            }
        }
        // Keep lopdf's word boundary between separate arrays, without adding
        // a trailing space before an explicit or positioned line break.
        gap |= op.operator == "TJ";
    }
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

pub(crate) async fn content(
    name: &str,
    media_type: &str,
    body: &[u8],
) -> Result<Content, Error> {
    if media_type.starts_with("image/") {
        return Err(Error::bad("Use the image preview for this file."));
    }
    if super::recording::is_recording(media_type) {
        return Err(Error::bad("Audio and video have no text preview."));
    }
    let bounded = |source: &str, truncated: bool| {
        let (part, shortened) = TextPage::prefix(source, 64_000);
        Content::Text(Text {
            text: part.to_owned(),
            truncated: truncated || shortened,
        })
    };
    if media_type == "application/pdf" {
        let document = pdf(body).await?;
        return Ok(bounded(&document.text, document.truncated));
    }
    if office::candidate(body) {
        return office::read(body).await.map(Content::Document);
    }
    let raw = std::str::from_utf8(body)
        .map_err(|_| failed())?
        .trim_start_matches('\u{feff}');
    let json = name
        .rsplit_once('.')
        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("json"))
        || media_type == "application/json"
        || media_type.ends_with("+json");
    let formatted = if json { formatted_json(raw) } else { None };
    Ok(bounded(formatted.as_deref().unwrap_or(raw), false))
}
