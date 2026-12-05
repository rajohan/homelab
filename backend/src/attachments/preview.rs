use super::{LIMIT, Metadata};
use crate::Error;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    process::Stdio,
    sync::LazyLock,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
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

/// Extract in a child with no provider credentials; closing the request also kills the child.
pub(crate) async fn pdf(bytes: &[u8]) -> Result<Text, Error> {
    let mut command = Command::new(std::env::current_exe().map_err(|_| failed())?);
    command
        .arg("pdf-text")
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    let mut child = command.spawn().map_err(|_| failed())?;
    let mut stdin = child.stdin.take().ok_or_else(failed)?;
    let stdout = child.stdout.take().ok_or_else(failed)?;
    tokio::time::timeout(Duration::from_secs(10), async {
        let send = async {
            stdin.write_all(bytes).await?;
            stdin.shutdown().await?;
            drop(stdin);
            Ok::<_, std::io::Error>(())
        };
        let receive = async {
            let mut result = Vec::new();
            stdout.take(2_000_001).read_to_end(&mut result).await?;
            Ok::<_, std::io::Error>(result)
        };
        let ((), result) = tokio::try_join!(send, receive).map_err(|_| failed())?;
        if result.len() > 2_000_000
            || !child.wait().await.map_err(|_| failed())?.success()
        {
            return Err(failed());
        }
        serde_json::from_slice(&result).map_err(|_| failed())
    })
    .await
    .map_err(|_| failed())?
}

/// Stdin/stdout helper, run before the async server starts, with bounded memory and document size.
pub(crate) fn extract() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "linux")]
    {
        let limit = libc::rlimit {
            rlim_cur: 512 * 1024 * 1024,
            rlim_max: 512 * 1024 * 1024,
        };
        // The pointer refers to an initialized rlimit and is used only during this call.
        if unsafe { libc::setrlimit(libc::RLIMIT_AS, &limit) } != 0 {
            return Err("Document helper could not set its memory limit.".into());
        }
    }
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
