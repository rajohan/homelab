//! Use native Alertmanager silences so expiry works during a worker outage.
//! The heartbeat is an independent receiver, not a Pushover notification.
use super::{Digest, Policy, Result, Sha256, Value, json};
use chrono::{DateTime, Utc};
use reqwest_mcp::{Client, Method};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};
use uuid::Uuid;

const URL: &str = "http://127.0.0.1:9093/api/v2";
const AUTHOR: &str = "homelab:notifications:v1";
const MAX: usize = 512;

fn plan(policy: &Policy, now: DateTime<Utc>) -> Result<BTreeMap<String, Value>> {
    let mut wanted = BTreeMap::new();
    if policy.phone_off {
        wanted.insert("phone".into(),json!({
            "createdBy":AUTHOR,"comment":"phone","startsAt":now,"endsAt":"2099-12-31T00:00:00Z",
            "matchers":[
                {"name":"alertname","value":".+","isEqual":true,"isRegex":true},
                {"name":"alertname","value":"Watchdog","isEqual":false,"isRegex":false}
            ]
        }));
    }
    for w in &policy.windows {
        if w.end <= now {
            continue;
        }
        for criteria in w.selectors() {
            let matchers: Vec<_> = criteria.iter().map(|c| c.matcher()).collect();
            let digest =
                Sha256::digest(serde_json::to_vec(&(w.start, w.end, &matchers))?);
            let id = format!("window:{}", hex::encode(digest));
            let item = json!({"createdBy":AUTHOR,"comment":id,"startsAt":w.start,"endsAt":w.end,"matchers":matchers});
            wanted.insert(id, item);
            if wanted.len() > MAX {
                return Err("too_many_notification_scopes".into());
            }
        }
    }
    Ok(wanted)
}

async fn send(
    client: &Client,
    method: Method,
    id: Option<Uuid>,
    data: Option<&Value>,
) -> Result<Vec<u8>> {
    let url = match id {
        Some(id) => format!("{URL}/silence/{id}"),
        None if method == Method::GET => format!("{URL}/silences?expired=false"),
        None => format!("{URL}/silences"),
    };
    let mut request = client.request(method, url);
    if let Some(data) = data {
        request = request
            .header("Content-Type", "application/json")
            .body(serde_json::to_vec(data)?);
    }
    let mut res = request.send().await?;
    if !res.status().is_success() {
        return Err("alertmanager_rejected_policy".into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await? {
        if bytes.len() + chunk.len() > 8_388_608 {
            return Err("alertmanager_response_too_large".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

#[derive(Default)]
struct Diff {
    keep: BTreeMap<String, Uuid>,
    expire: BTreeSet<Uuid>,
}

fn instant(value: &Value) -> Result<DateTime<Utc>> {
    Ok(value.as_str().ok_or("missing_silence_time")?.parse()?)
}

fn criteria(row: &Value) -> Result<Vec<String>> {
    let values = row["matchers"].as_array().ok_or("invalid_alert_matcher")?;
    let mut items = values
        .iter()
        .map(|m| {
            (
                m["name"].clone(),
                m["value"].clone(),
                m["isRegex"].clone(),
                m["isEqual"].as_bool().unwrap_or(true),
            )
        })
        .map(|fields| serde_json::to_string(&fields))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    items.sort();
    Ok(items)
}

async fn compare(client: &Client, wanted: &BTreeMap<String, Value>) -> Result<Diff> {
    let mut diff = Diff::default();
    let list: Vec<Value> =
        serde_json::from_slice(&send(client, Method::GET, None, None).await?)?;
    for row in list {
        if row["createdBy"] != AUTHOR || row["status"]["state"] == "expired" {
            continue;
        }
        let Some(key) = row["comment"]
            .as_str()
            .filter(|v| *v == "phone" || v.starts_with("window:"))
        else {
            continue;
        };
        let id = Uuid::parse_str(row["id"].as_str().ok_or("invalid_silence_id")?)?;
        // Alertmanager may move a past start up to the instant of creation.
        let now = Utc::now();
        if let Some(expected) = wanted.get(key)
            && !diff.keep.contains_key(key)
            && instant(&expected["endsAt"])?.timestamp_millis()
                == instant(&row["endsAt"])?.timestamp_millis()
            && instant(&expected["startsAt"])?.max(now).timestamp_millis()
                == instant(&row["startsAt"])?.max(now).timestamp_millis()
            && criteria(expected)? == criteria(&row)?
        {
            diff.keep.insert(key.to_owned(), id);
        } else {
            diff.expire.insert(id);
        }
    }
    Ok(diff)
}

pub(super) async fn sync(policy: &Policy) -> Result<Option<Uuid>> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest_mcp::redirect::Policy::none())
        .timeout(Duration::from_secs(2))
        .build()?;
    let mut wanted = plan(policy, Utc::now())?;
    let mut diff = compare(&client, &wanted).await?;
    if !diff.expire.is_empty() || diff.keep.len() != wanted.len() {
        // Add first, including overlapping windows. A partial failure is
        // retried from observed remote state, never by replaying a delete list.
        for (key, body) in &wanted {
            if !diff.keep.contains_key(key) && instant(&body["endsAt"])? > Utc::now() {
                send(&client, Method::POST, None, Some(body)).await?;
            }
        }
        for id in diff.expire {
            send(&client, Method::DELETE, Some(id), None).await?;
        }
        let now = Utc::now();
        wanted.retain(|_, body| instant(&body["endsAt"]).is_ok_and(|end| end > now));
        diff = compare(&client, &wanted).await?;
        if !diff.expire.is_empty() || diff.keep.len() != wanted.len() {
            return Err("notification_policy_not_confirmed".into());
        }
    }
    Ok(diff.keep.get("phone").copied())
}
