use crate::{
    Error,
    browser::{console, download::valid_reference, image::Image},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Content<'a> {
    #[serde(borrow)]
    content: [Image<'a>; 1],
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Element<'a> {
    #[serde(rename = "ref")]
    reference: &'a str,
    role: &'a str,
    label: &'a str,
    actions: Vec<&'a str>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Frame<'a> {
    observation_id: Uuid,
    url: Option<&'a str>,
    title: &'a str,
    outline: &'a str,
    complete: bool,
    #[serde(borrow)]
    refs: Vec<Element<'a>>,
    representation: Option<&'a str>,
    width: Option<usize>,
    height: Option<usize>,
    #[serde(borrow)]
    content: Option<Content<'a>>,
    tabs: Option<Value>,
    download_links: Option<Vec<NamedReference<'a>>>,
    fill_fields: Option<Vec<NamedReference<'a>>>,
    page_links: Option<Vec<PageLink<'a>>>,
    page_scroll: Option<Vec<&'a str>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PageLink<'a> {
    label: &'a str,
    url: &'a str,
}

fn check_links(links: &[PageLink<'_>], source: &str, scope: &str) -> Result<(), Error> {
    let source = url::Url::parse(source).map_err(|_| invalid())?;
    if source.scheme() != "https" || !(1..=24).contains(&links.len()) {
        return Err(invalid());
    }
    let mut seen = HashSet::new();
    let mut bytes = 0;
    for link in links {
        bytes += link.label.len() + link.url.len();
        let target = url::Url::parse(link.url).map_err(|_| invalid())?;
        if bytes > 24 * 1024
            || link.url.len() > 2048
            || target.as_str() != link.url
            || target.origin() != source.origin()
            || !target.username().is_empty()
            || target.password().is_some()
            || target.query().is_some()
            || target.fragment().is_some()
            || homelab_browser::website(link.url, scope).is_none()
            || link.label.trim().is_empty()
            || link.label.encode_utf16().count() > 120
            || link.label.chars().any(char::is_control)
            || !seen.insert(link.url)
        {
            return Err(invalid());
        }
    }
    Ok(())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedReference<'a> {
    #[serde(rename = "ref")]
    reference: &'a str,
    label: &'a str,
}
fn check_named_refs(refs: &[NamedReference<'_>], prefix: char) -> Result<(), Error> {
    if !(1..=100).contains(&refs.len()) {
        return Err(invalid());
    }
    let mut seen = HashSet::new();
    let generation = refs[0].reference.split_once(':').map(|p| p.0);
    for item in refs {
        if !crate::browser::download::numbered_reference(item.reference, prefix)
            || item.reference.split_once(':').map(|p| p.0) != generation
            || !seen.insert(item.reference)
            || item.label.trim().is_empty()
            || item.label.encode_utf16().count() > 256
        {
            return Err(invalid());
        }
    }
    Ok(())
}
fn invalid() -> Error {
    Error::precondition("The browser returned an invalid observation.")
}
pub(super) fn validate(
    mut result: Value,
    scope: &str,
    allow_text: bool,
    download_grant: Option<&Value>,
    interactive: bool,
) -> Result<(Value, Option<Value>), Error> {
    let frame = Frame::deserialize(&result)?;
    if frame.refs.len() > 300
        || frame.title.encode_utf16().count() > 2048
        || frame.outline.encode_utf16().count() > 65536
        || frame
            .url
            .is_some_and(|u| homelab_browser::website(u, scope).is_none())
        || (frame.url.is_none() && !frame.refs.is_empty())
    {
        return Err(invalid());
    }
    let mut seen = HashSet::new();
    let mut document = None;
    for e in &frame.refs {
        let prefix = e.reference.split_once(':').map(|p| p.0);
        if !valid_reference(e.reference)
            || !seen.insert(e.reference)
            || document.is_some() && prefix != document
            || e.label.encode_utf16().count() > 256
            || e.role.encode_utf16().count() > 64
            || !(1..=3).contains(&e.actions.len())
            || e.actions
                .iter()
                .any(|a| !matches!(*a, "click" | "type" | "upload"))
            || e.actions.iter().collect::<HashSet<_>>().len() != e.actions.len()
        {
            return Err(invalid());
        }
        document = prefix;
    }
    match (
        frame.representation,
        frame.width,
        frame.height,
        frame.content,
    ) {
        (None, Some(width), Some(height), Some(image))
            if result.get("representation").is_none() =>
        {
            image.content[0].check(width, height)?
        }
        (Some("text"), None, None, None)
            if allow_text
                && ["width", "height", "content"]
                    .iter()
                    .all(|k| result.get(k).is_none())
                && frame.refs.is_empty()
                && frame.tabs.is_some()
                && !frame.complete
                && (frame.url.is_some() || frame.outline.is_empty()) => {}
        _ => return Err(invalid()),
    }
    let tabs = frame
        .tabs
        .map(|t| console::scoped_tabs(t, scope).ok_or_else(invalid))
        .transpose()?;
    if let Some(tabs) = &tabs
        && !tabs["items"].as_array().is_some_and(|items| {
            items
                .iter()
                .any(|t| t["id"] == tabs["selectedId"] && t["url"].as_str() == frame.url)
        })
    {
        return Err(invalid());
    }
    let title = if frame.url.is_some() { frame.title } else { "" };
    if let Some(links) = frame.page_links {
        if !interactive || frame.representation != Some("text") {
            return Err(invalid());
        }
        check_links(&links, frame.url.ok_or_else(invalid)?, scope)?;
    }
    let mut preview = frame.representation.is_none().then(||json!({"observationId":frame.observation_id,"url":frame.url,"title":title,"refs":result["refs"]}));
    if frame.download_links.is_some()
        || frame.fill_fields.is_some()
        || frame.page_scroll.is_some()
    {
        if frame.representation != Some("text") || frame.url.is_none() {
            return Err(invalid());
        }
        let mut text_frame = json!({"representation":"text","observationId":frame.observation_id,"url":frame.url,"title":title,"refs":[]});
        if let Some(directions) = frame.page_scroll {
            if !interactive
                || !matches!(directions.as_slice(), ["up"] | ["down"] | ["up", "down"])
            {
                return Err(invalid());
            }
            text_frame["pageScroll"] = json!(directions);
        }
        if let Some(fields) = frame.fill_fields {
            if !interactive {
                return Err(invalid());
            }
            check_named_refs(&fields, 'f')?;
            text_frame["fillFields"] = result["fillFields"].clone();
        }
        if let Some(links) = frame.download_links {
            let grant = download_grant.ok_or_else(invalid)?;
            let site = frame
                .url
                .and_then(|u| url::Url::parse(u).ok())
                .ok_or_else(invalid)?;
            if site.scheme() != "https"
                || grant["origin"] != site.origin().ascii_serialization()
            {
                return Err(invalid());
            }
            check_named_refs(&links, 'p')?;
            text_frame["downloadGrant"] = grant.clone();
            text_frame["downloadLinks"] = result["downloadLinks"].clone();
        }
        preview = Some(text_frame);
    }
    if frame.url.is_none() {
        result["title"] = json!("")
    }
    if let Some(tabs) = tabs {
        result["tabs"] = tabs
    }
    Ok((result, preview))
}
