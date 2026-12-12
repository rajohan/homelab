use crate::browser::{console, image::Image};
#[cfg(unix)]
use crate::{Error, browser::download::valid_reference};
use serde::Deserialize;
use serde_json::{Value, json};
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
    /// Console and loading problems the page reported since the last observation.
    #[schemars(length(max = 21))]
    diagnostics: Option<Vec<&'a str>>,
}
#[derive(Deserialize, serde::Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct PageLink<'a> {
    label: &'a str,
    url: &'a str,
}

const SCROLL_DIRECTIONS: [&[&str]; 3] = [&["up"], &["down"], &["up", "down"]];

/// The host forwards the validated frame, preserving optional keys as received. The
/// two accepted representations have mutually exclusive pixel and text fields.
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
    shape["properties"]["pageScroll"] =
        json!({"anyOf":[{"enum":SCROLL_DIRECTIONS},{"type":"null"}]});
    shape["oneOf"] = json!([
        {"required":["width","height","content"],
         "properties":{"width":{"type":"integer","minimum":1,"maximum":8192},"height":{"type":"integer","minimum":1,"maximum":8192},"content":{"type":"object"},
                       "representation":false}},
        {"required":["representation","tabs"],
         "properties":{"representation":{"const":"text"},"tabs":{"type":"object"},"refs":{"maxItems":0},"complete":{"const":false},
                       "width":false,"height":false,"content":false}}
    ]);
    shape
}

#[cfg(unix)]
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
    allow_text: bool,
    download_grant: Option<&Value>,
    interactive: bool,
    page_origin: Option<&str>,
) -> Result<(Value, Option<Value>), Error> {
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
    let windows_image = allow_text && frame.representation.is_none();
    let page = windows_image && page_origin.is_some();
    if page
        && (!interactive
            || frame.tabs.is_none()
            || frame
                .url
                .and_then(|u| url::Url::parse(u).ok())
                .is_none_or(|u| {
                    u.scheme() != "https"
                        || Some(u.origin().ascii_serialization().as_str()) != page_origin
                }))
    {
        return Err(invalid());
    }
    let mut seen = HashSet::new();
    let mut document = None;
    for e in &frame.refs {
        let prefix = e.reference.split_once(':').map(|p| p.0);
        let reference_valid = if page {
            crate::browser::download::numbered_reference(e.reference, 'e')
                && e.actions.as_slice() == ["click"]
        } else {
            valid_reference(e.reference)
        };
        if !reference_valid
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
        if !interactive || !allow_text {
            return Err(invalid());
        }
        check_links(&links, frame.url.ok_or_else(invalid)?, scope)?;
    }
    if windows_image && !page {
        // Older paired clients return images even for a tab listing. They cannot bind
        // document input to the operator's handoff. Preserve their scoped tab strip only.
        let mut strip = tabs.ok_or_else(invalid)?;
        let origin_only = |value: &Value| {
            value
                .as_str()
                .and_then(|s| url::Url::parse(s).ok())
                .map(|u| u.origin().ascii_serialization())
        };
        for tab in strip["items"].as_array_mut().ok_or_else(invalid)? {
            tab["url"] = json!(origin_only(&tab["url"]));
            tab["title"] = json!("");
        }
        return Ok((
            json!({
                "observationId":frame.observation_id, "url":origin_only(&result["url"]), "title":"",
                "outline":"", "complete":false, "refs":[], "representation":"text", "tabs":strip
            }),
            None,
        ));
    }
    let mut saved = json!({"observationId":frame.observation_id,"url":frame.url,"title":title,"refs":result["refs"]});
    let mut keep = frame.representation.is_none();
    if page {
        saved["pageOrigin"] = json!(page_origin);
        saved["width"] = json!(frame.width);
        saved["height"] = json!(frame.height);
    } else if !keep {
        saved["representation"] = json!("text");
    }
    if frame.download_links.is_some()
        || frame.fill_fields.is_some()
        || frame.page_scroll.is_some()
    {
        if !allow_text || frame.url.is_none() {
            return Err(invalid());
        }
        if let Some(directions) = frame.page_scroll {
            if !interactive || !SCROLL_DIRECTIONS.contains(&directions.as_slice()) {
                return Err(invalid());
            }
            saved["pageScroll"] = json!(directions);
        }
        if let Some(fields) = frame.fill_fields {
            if !interactive {
                return Err(invalid());
            }
            check_named_refs(&fields, 'f')?;
            saved["fillFields"] = result["fillFields"].clone();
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
            saved["downloadGrant"] = grant.clone();
            saved["downloadLinks"] = result["downloadLinks"].clone();
        }
        keep = true;
    }
    let preview = keep.then_some(saved);
    if frame.url.is_none() {
        result["title"] = json!("")
    }
    if let Some(tabs) = tabs {
        result["tabs"] = tabs
    }
    Ok((result, preview))
}
