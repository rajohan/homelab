use super::{
    live::{self, QueryParams},
    view_contract as spec, *,
};
use axum::{
    Json,
    body::Bytes,
    extract::{Extension, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::time::Duration;

pub(super) async fn viewer(
    State(pool): State<PgPool>,
    Extension(caller): Extension<Caller>,
    Query(q): Query<QueryParams>,
    body: Bytes,
) -> Response {
    let response = match viewer_inner(&pool, caller, q, body).await {
        Ok(r) => r,
        Err(e) => {
            let status =
                if e.0 == StatusCode::PRECONDITION_FAILED && e.1 == "STEP_UP_REQUIRED" {
                    StatusCode::PRECONDITION_FAILED
                } else {
                    StatusCode::CONFLICT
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
async fn viewer_inner(
    pool: &PgPool,
    caller: Caller,
    q: QueryParams,
    body: Bytes,
) -> Result<Response, Error> {
    let Caller::Browser(who) = caller else {
        return Err(Error::forbidden("Sign in to view this browser."));
    };
    if body.len() > 64 * 1024 {
        return Err(spec::invalid());
    }
    let req: Value = serde_json::from_slice(&body)?;
    if !spec::valid(&req) {
        return Err(spec::invalid());
    }
    let r = live::route(pool, &who.owner, &q).await?;
    let epoch = q.epoch.ok_or_else(spec::invalid)?;
    if r.desktop.is_none() || (req["kind"] != "preview" && !r.control) {
        return Err(Error::forbidden("The Windows browser is unavailable."));
    }
    if req["kind"] == "foreground" {
        let reply = windows::foreground(pool, who, q.id, epoch, &r, req).await?;
        if reply["status"] == "verify" {
            return Ok((StatusCode::ACCEPTED, Json(reply)).into_response());
        }
        return Ok(Json(reply).into_response());
    }
    let reply = host_http::json_request(
        r.host,
        "/viewer",
        json!({"owner":who.owner,"accessId":q.id,"epoch":epoch,"request":req}),
        if req["kind"] == "preview" || req["preview"].is_object() {
            3 * 1024 * 1024 + 1024
        } else {
            64 * 1024
        },
        Duration::from_secs(9),
    )
    .await?;
    who.revalidate(false).await?;
    if live::route(pool, &who.owner, &q).await? != r {
        return Err(Error::conflict("Browser control changed."));
    }
    response(&req, &reply, r.control)
}
fn response(req: &Value, v: &Value, control: bool) -> Result<Response, Error> {
    let invalid = spec::invalid;
    let json_response = |j: Value| Ok(Json(j).into_response());
    match req["kind"].as_str() {
        Some("embed")
            if matches!(
                v["presentation"].as_str(),
                Some("available" | "embedded" | "detached")
            ) && spec::id(&v["ticket"])
                && spec::id(&v["tabId"])
                && spec::id(&v["documentId"]) =>
        {
            json_response(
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
            json_response(j)
        }
        Some("viewport") if v["ok"] == true && spec::viewport(&v["viewport"]) => {
            json_response(json!({"ok":true,"viewport":v["viewport"]}))
        }
        Some("clipboard") if v["ok"] == false => json_response(json!({"ok":false})),
        Some("clipboard")
            if v["ok"] == true
                && v["text"]
                    .as_str()
                    .is_some_and(|s| s.encode_utf16().count() <= 8192) =>
        {
            json_response(json!({"ok":true,"text":v["text"]}))
        }
        Some("context") if v.get("link").is_some_and(spec::link) => {
            json_response(json!({"link":v["link"]}))
        }
        Some("preview") => frame(v, &req["previousFrame"], control),
        Some("input") if v["effect"] == "unverified" => {
            if req["input"]["action"] == "move"
                && let Some(cursor) = spec::cursor(&v["cursor"])
            {
                let mut r = Json(json!({"effect":"unverified"})).into_response();
                r.headers_mut().insert(
                    "x-browser-cursor",
                    HeaderValue::from_str(cursor).map_err(|_| invalid())?,
                );
                return Ok(r);
            }
            if req["preview"].is_object() && v["preview"].is_object() {
                frame(&v["preview"], &req["preview"]["previousFrame"], control)
            } else {
                json_response(json!({"effect":"unverified"}))
            }
        }
        _ => Err(invalid()),
    }
}
fn frame(v: &Value, previous: &Value, control: bool) -> Result<Response, Error> {
    let mut h = HeaderMap::new();
    for (name, key) in [
        ("x-browser-document", "documentId"),
        ("x-browser-tab", "tabId"),
        ("x-browser-frame", "frameId"),
    ] {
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
        h.insert(
            "x-browser-windows-security",
            HeaderValue::from_static("pending"),
        );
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
