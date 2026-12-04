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
    download_links: Option<Vec<DownloadLink<'a>>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DownloadLink<'a> {
    #[serde(rename = "ref")]
    reference: &'a str,
    label: &'a str,
}
fn invalid() -> Error {
    Error::precondition("The browser returned an invalid observation.")
}
pub(super) fn validate(
    mut result: Value,
    scope: &str,
    allow_text: bool,
    download_grant: Option<&Value>,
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
    let preview = if let Some(links) = frame.download_links {
        let grant = download_grant.ok_or_else(invalid)?;
        let site = frame
            .url
            .and_then(|u| url::Url::parse(u).ok())
            .ok_or_else(invalid)?;
        if frame.representation != Some("text")
            || site.scheme() != "https"
            || grant["origin"] != site.origin().ascii_serialization()
            || !(1..=100).contains(&links.len())
        {
            return Err(invalid());
        }
        for link in links {
            let prefix = link.reference.split_once(':').map(|p| p.0);
            if !valid_reference(link.reference)
                || !seen.insert(link.reference)
                || document.is_some() && prefix != document
                || link.label.trim().is_empty()
                || link.label.encode_utf16().count() > 256
            {
                return Err(invalid());
            }
            document = prefix;
        }
        Some(
            json!({"observationId":frame.observation_id,"url":frame.url,"title":title,"refs":[],"downloadGrant":grant,"downloadLinks":result["downloadLinks"]}),
        )
    } else {
        frame.representation.is_none().then(||json!({"observationId":frame.observation_id,"url":frame.url,"title":title,"refs":result["refs"]}))
    };
    if frame.url.is_none() {
        result["title"] = json!("")
    }
    if let Some(tabs) = tabs {
        result["tabs"] = tabs
    }
    Ok((result, preview))
}
