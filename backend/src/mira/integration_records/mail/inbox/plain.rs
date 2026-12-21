//! Extract readable text from HTML-only mail for the agent. This does not confer trust.
//! Tokenization never runs sender code, loads resources or constructs a browser document.
use html5gum::{DefaultEmitter, Token, Tokenizer};

fn block(name: &[u8]) -> bool {
    matches!(
        name,
        b"p" | b"div"
            | b"li"
            | b"tr"
            | b"br"
            | b"hr"
            | b"blockquote"
            | b"h1"
            | b"h2"
            | b"h3"
            | b"h4"
            | b"h5"
            | b"h6"
            | b"pre"
    )
}

fn separate(text: &mut String) {
    if !text.is_empty() && !text.ends_with(char::is_whitespace) {
        text.push(' ');
    }
}

fn link(bytes: &[u8]) -> Option<String> {
    let href = std::str::from_utf8(bytes).ok()?.trim();
    if href.len() > 4096 || href.chars().any(char::is_control) {
        return None;
    }
    let url = url::Url::parse(href).ok()?;
    (matches!(url.scheme(), "https" | "http" | "mailto")
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| href.to_owned())
}

pub(super) fn extract(html: &str) -> String {
    let mut emitter = DefaultEmitter::default();
    emitter.naively_switch_states(true);
    let mut text = String::new();
    let mut skipped = None;
    let mut link_target = None;
    let mut space = false;
    let mut pre = false;
    for Ok(token) in Tokenizer::new_with_emitter(html, emitter) {
        if let Some(name) = &skipped {
            if matches!(token, Token::EndTag(ref tag) if &tag.name == name) {
                skipped = None;
            }
            continue;
        }
        let name = match &token {
            Token::StartTag(tag) => tag.name.as_slice(),
            Token::EndTag(tag) => tag.name.as_slice(),
            _ => &[],
        };
        if block(name) && !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        match token {
            Token::StartTag(ref tag) => match name {
                b"script" | b"style" | b"title" | b"template" | b"iframe"
                | b"noscript" | b"svg" => {
                    if !tag.self_closing || name != b"svg" {
                        skipped = Some(tag.name.clone());
                    }
                }
                b"pre" => pre = true,
                b"a" => {
                    link_target = tag.attributes.get(&b"href"[..]).and_then(|v| link(v))
                }
                b"img" => {
                    if let Some(alt) = tag.attributes.get(&b"alt"[..]) {
                        let label = String::from_utf8_lossy(alt);
                        if !label.trim().is_empty() {
                            separate(&mut text);
                            text.push_str(label.trim());
                            space = true;
                        }
                    }
                }
                _ => (),
            },
            Token::EndTag(_) => match name {
                b"pre" => pre = false,
                b"a" => {
                    if let Some(href) = link_target.take()
                        && !text.ends_with(&href)
                    {
                        separate(&mut text);
                        text.push_str(&href);
                        space = true;
                    }
                }
                b"td" | b"th" => space = true,
                _ => (),
            },
            Token::String(bytes) => {
                let value = String::from_utf8_lossy(&bytes);
                if pre {
                    text.push_str(&value);
                    continue;
                }
                for ch in value.chars() {
                    if ch.is_whitespace() {
                        space = true;
                    } else {
                        if space {
                            separate(&mut text);
                        }
                        space = false;
                        text.push(ch);
                    }
                }
            }
            _ => (),
        }
    }
    text.truncate(text.trim_end().len());
    text
}
