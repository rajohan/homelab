use super::{
    live::{self, QueryParams},
    view_contract as spec, *,
};
use axum::{
    Json,
    extract::{Extension, Query, State, rejection::JsonRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use homelab_browser::wire::viewer as wire;
use std::time::Duration;

// A desktop RPC can spend 15 seconds reaching the PC and returning its receipt.
pub(crate) const RESPONSE_TIMEOUT: Duration = Duration::from_secs(18);

pub(super) async fn viewer(
    State(pool): State<PgPool>,
    Extension(caller): Extension<Caller>,
    Query(q): Query<QueryParams>,
    body: Result<Json<Value>, JsonRejection>,
) -> Response {
    let response = match viewer_inner(&pool, caller, q, body).await {
        Ok(r) => r,
        Err(e) => {
            let status =
                if e.0 == StatusCode::PRECONDITION_FAILED && e.1 != "STEP_UP_REQUIRED" {
                    StatusCode::CONFLICT
                } else {
                    e.0
                };
            (status, Json(json!({"ok":false}))).into_response()
        }
    };
    private(response)
}
pub(super) fn private(mut response: Response) -> Response {
    let h = response.headers_mut();
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}
pub(super) fn checked<T: serde::de::DeserializeOwned>(
    value: Value,
) -> Result<Value, Error> {
    T::deserialize(&value).map_err(|_| spec::invalid())?;
    Ok(value)
}
fn json_response<T: serde::de::DeserializeOwned>(
    value: Value,
) -> Result<Response, Error> {
    Ok(Json(checked::<T>(value)?).into_response())
}

async fn viewer_inner(
    pool: &PgPool,
    caller: Caller,
    q: QueryParams,
    body: Result<Json<Value>, JsonRejection>,
) -> Result<Response, Error> {
    let Caller::Browser(who) = caller else {
        return Err(Error::forbidden("Sign in to view this browser."));
    };
    let Json(req) = body.map_err(|_| spec::invalid())?;
    if !spec::valid(&req) {
        return Err(spec::invalid());
    }
    let r = live::route(pool, &who.owner, &q).await?;
    let epoch = q.epoch.ok_or_else(spec::invalid)?;
    // The picture and the console of the tab on show are for anyone who may view it.
    let reading = matches!(req["kind"].as_str(), Some("preview" | "console"));
    if r.desktop.is_none() || (!reading && !r.input) {
        return Err(Error::forbidden("The Windows browser is unavailable."));
    }
    // Taking control proves the sign-in anew. Input beside Mira asks the same of it.
    if !r.control && !reading {
        windows::beside(&who, q.id, epoch).await?;
    }
    if req["kind"] == "foreground" {
        let reply = windows::foreground(pool, who, q.id, epoch, &r, req).await?;
        if reply["status"] == "verify" {
            return Ok((
                StatusCode::ACCEPTED,
                Json(checked::<wire::Verification>(reply)?),
            )
                .into_response());
        }
        return json_response::<wire::Window>(reply);
    }
    let reply = host_http::json_request(
        r.host,
        "/viewer",
        json!({"owner":who.owner,"accessId":q.id,"epoch":epoch,"request":req}),
        if req["kind"] == "preview" || req["preview"].is_object() {
            3 * 1024 * 1024 + 1024
        } else if req["kind"] == "clipboard" {
            wire::ClipboardReply::LIMIT
        } else if req["kind"] == "console" {
            wire::Console::LIMIT
        } else {
            64 * 1024
        },
        RESPONSE_TIMEOUT,
    )
    .await?;
    who.revalidate(false).await?;
    if live::route(pool, &who.owner, &q).await? != r {
        return Err(Error::conflict("Browser control changed."));
    }
    response(&req, &reply, r.input)
}
fn response(req: &Value, v: &Value, control: bool) -> Result<Response, Error> {
    let invalid = spec::invalid;
    match req["kind"].as_str() {
        Some("embed")
            if matches!(
                v["presentation"].as_str(),
                Some("available" | "embedded" | "detached")
            ) && spec::id(&v["ticket"])
                && spec::id(&v["tabId"])
                && spec::id(&v["documentId"]) =>
        {
            json_response::<wire::Surface>(
                json!({"presentation":v["presentation"],"ticket":v["ticket"],"tabId":v["tabId"],"documentId":v["documentId"]}),
            )
        }
        Some("foreground" | "devtools")
            if v["ok"] == true && v.get("focused").is_none_or(Value::is_boolean) =>
        {
            let mut j = json!({"ok":true});
            if let Some(f) = v.get("focused") {
                j["focused"] = f.clone();
            }
            json_response::<wire::Window>(j)
        }
        Some("viewport") if v["ok"] == true && spec::viewport(&v["viewport"]) => {
            json_response::<wire::Size>(json!({"ok":true,"viewport":v["viewport"]}))
        }
        Some("clipboard") => {
            Ok(Json(wire::ClipboardReply::checked(v).ok_or_else(invalid)?)
                .into_response())
        }
        Some("console") => json_response::<wire::Console>(v.clone()),
        Some("context") if v.get("link").is_some_and(spec::link) => {
            let image = v.get("image").filter(|i| spec::link(i));
            json_response::<wire::Context>(json!({"link":v["link"],"image":image}))
        }
        Some("preview") => frame(v, &req["previousFrame"], control),
        Some("input") if v["effect"] == "unverified" => {
            if req["input"]["action"] == "move"
                && let Some(cursor) = spec::cursor(&v["cursor"])
            {
                let mut r = json_response::<wire::Moved>(json!({"effect":"unverified"}))?;
                r.headers_mut().insert(
                    CURSOR,
                    HeaderValue::from_str(cursor).map_err(|_| invalid())?,
                );
                return Ok(r);
            }
            if req["preview"].is_object() && v["preview"].is_object() {
                frame(&v["preview"], &req["preview"]["previousFrame"], control)
            } else {
                json_response::<wire::Moved>(json!({"effect":"unverified"}))
            }
        }
        _ => Err(invalid()),
    }
}
pub(super) const DOCUMENT: &str = "x-browser-document";
pub(super) const TAB: &str = "x-browser-tab";
pub(super) const FRAME: &str = "x-browser-frame";
pub(super) const SECURITY: &str = "x-browser-windows-security";
/// Where the model last acted: two fractions of the page and the action's number.
pub(super) const AGENT: &str = "x-browser-agent";
pub(super) const CURSOR: &str = "x-browser-cursor";
fn frame(v: &Value, previous: &Value, control: bool) -> Result<Response, Error> {
    let mut h = HeaderMap::new();
    for (name, key) in [(DOCUMENT, "documentId"), (TAB, "tabId"), (FRAME, "frameId")] {
        if key == "frameId" && v.get(key).is_none() {
            continue;
        }
        let id = v[key]
            .as_str()
            .filter(|_| spec::id(&v[key]))
            .ok_or_else(spec::invalid)?;
        h.insert(
            name,
            HeaderValue::from_str(id).map_err(|_| spec::invalid())?,
        );
    }
    if control && v["securityPrompt"] == true {
        h.insert(SECURITY, HeaderValue::from_static("pending"));
    }
    let agent = &v["agent"];
    if let (Some(x), Some(y), Some(serial)) = (
        agent["x"].as_f64(),
        agent["y"].as_f64(),
        agent["serial"].as_u64(),
    ) && (0.0..=1.0).contains(&x)
        && (0.0..=1.0).contains(&y)
        && let Ok(value) = HeaderValue::from_str(&format!("{x:.4},{y:.4},{serial}"))
    {
        h.insert(AGENT, value);
    }
    if v["pending"] == true {
        return Ok((StatusCode::ACCEPTED, h).into_response());
    }
    if v["unchanged"] == true {
        if !spec::id(previous) || v["frameId"] != *previous {
            return Err(spec::invalid());
        }
        return Ok((StatusCode::NO_CONTENT, h).into_response());
    }
    if v["mediaType"] != "image/jpeg" {
        return Err(spec::invalid());
    }
    let encoded = v["data"]
        .as_str()
        .filter(|s| (4..=3 * 1024 * 1024).contains(&s.len()))
        .ok_or_else(spec::invalid)?;
    let bytes = STANDARD.decode(encoded).map_err(|_| spec::invalid())?;
    if !bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Err(spec::invalid());
    }
    let dims = imagesize::blob_size(&bytes).map_err(|_| spec::invalid())?;
    if dims.width == 0
        || dims.height == 0
        || dims.width > 8192
        || dims.height > 8192
        || v["width"].as_u64() != Some(dims.width as u64)
        || v["height"].as_u64() != Some(dims.height as u64)
    {
        return Err(spec::invalid());
    }
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"));
    Ok((h, bytes).into_response())
}
