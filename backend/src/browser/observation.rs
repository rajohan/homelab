use crate::browser::{console, image::Image};
#[cfg(unix)]
use crate::{Error, browser::download::valid_reference};
use serde::Deserialize;
use serde_json::Value;
#[cfg(unix)]
use serde_json::json;
#[cfg(unix)]
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Deserialize, serde::Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Content<'a> {
    #[serde(borrow)]
    content: [Image<'a>; 1],
}
#[derive(Deserialize, serde::Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Element<'a> {
    #[serde(rename = "ref")]
    reference: &'a str,
    role: &'a str,
    label: &'a str,
    #[schemars(with = "Vec<console::Action>", length(min = 1, max = 3))]
    actions: Vec<&'a str>,
}
#[derive(Deserialize, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Frame<'a> {
    observation_id: Uuid,
    url: Option<&'a str>,
    title: &'a str,
    outline: &'a str,
    complete: bool,
    #[serde(borrow)]
    refs: Vec<Element<'a>>,
    width: Option<usize>,
    height: Option<usize>,
    #[serde(borrow)]
    content: Option<Content<'a>>,
    tabs: Option<Value>,
    download_links: Option<Vec<NamedReference<'a>>>,
    /// Console and loading problems the page reported since the last observation.
    #[schemars(length(max = 21))]
    diagnostics: Option<Vec<&'a str>>,
}
/// The host forwards the validated frame, preserving optional keys as received.
pub(super) fn schema() -> Value {
    let mut settings =
        schemars::generate::SchemaSettings::draft2020_12().for_deserialize();
    settings.inline_subschemas = true;
    settings.meta_schema = None;
    let mut shape = settings
        .into_generator()
        .into_root_schema_for::<Frame>()
        .to_value();
    // The host replaces a supplied tab strip with the serialized, scoped tabs.
    shape["properties"]["tabs"] =
        crate::mcp::serialized_schema::<Option<console::Tabs>>();
    shape
}

#[derive(Deserialize, serde::Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct NamedReference<'a> {
    #[serde(rename = "ref")]
    reference: &'a str,
    label: &'a str,
}
#[cfg(unix)]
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
#[cfg(unix)]
fn invalid() -> Error {
    Error::precondition("The browser returned an invalid observation.")
}
#[cfg(unix)]
pub(crate) fn validate(
    mut result: Value,
    scope: &str,
    download_grant: Option<&Value>,
) -> Result<(Value, Value), Error> {
    let frame = Frame::deserialize(&result)?;
    if frame.refs.len() > 300
        || frame.title.encode_utf16().count() > 2048
        || frame.outline.encode_utf16().count() > 65536
        || frame
            .url
            .is_some_and(|u| homelab_browser::website(u, scope).is_none())
        || (frame.url.is_none() && !frame.refs.is_empty())
        || frame.diagnostics.as_ref().is_some_and(|lines| {
            lines.len() > 21 || lines.iter().any(|l| l.encode_utf16().count() > 512)
        })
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
    let (Some(width), Some(height), Some(image)) =
        (frame.width, frame.height, frame.content)
    else {
        return Err(invalid());
    };
    image.content[0].check(width, height)?;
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
    let mut saved = json!({"observationId":frame.observation_id,"url":frame.url,"title":title,"refs":result["refs"]});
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
        saved["downloadGrant"] = grant.clone();
        saved["downloadLinks"] = result["downloadLinks"].clone();
    }
    if frame.url.is_none() {
        result["title"] = json!("")
    }
    if let Some(tabs) = tabs {
        result["tabs"] = tabs
    }
    Ok((result, saved))
}
