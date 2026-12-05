//! Manual Codex runs use the same host queue as the dashboard. Each action belongs to one tool receipt.
use super::*;
use crate::mira::authority::RunPrincipal;
use serde::Serialize;
use sqlx::{Postgres, Transaction};
use tokio::time::{Duration, sleep, timeout};

pub(crate) fn handles(op: &str) -> bool {
    matches!(
        op,
        "mira_browser_observe"
            | "mira_browser_wait"
            | "mira_browser_tabs"
            | "mira_browser_navigate"
            | "mira_browser_input"
            | "mira_browser_download"
    )
}
pub(crate) fn visual(op: &str) -> bool {
    matches!(op, "mira_browser_observe" | "mira_browser_tabs")
}
fn expired() -> Error {
    Error::conflict(
        "Browser control or the command changed. Check the current browser before continuing.",
    )
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Navigate {
    url: String,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(
    tag = "action",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Tab {
    List {},
    Open { url: String },
    Select { tab_id: Uuid },
    Close { tab_id: Uuid },
}
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Download {
    observation_id: Uuid,
    #[serde(rename = "ref")]
    reference: String,
    name: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Input {
    observation_id: Uuid,
    #[serde(flatten)]
    operation: Action,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Action {
    Click {
        r#ref: String,
    },
    Type {
        r#ref: String,
        text: String,
        replace: bool,
    },
    ClickAt {
        x: u16,
        y: u16,
        #[serde(skip_serializing_if = "Option::is_none")]
        button: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        count: Option<u8>,
    },
    Move {
        x: u16,
        y: u16,
    },
    Drag {
        x: u16,
        y: u16,
        to_x: u16,
        to_y: u16,
    },
    Scroll(Scroll),
    Key {
        #[serde(skip_serializing_if = "Option::is_none")]
        r#ref: Option<String>,
        key: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        modifiers: Option<Vec<String>>,
    },
    TypeText {
        text: String,
    },
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields, rename_all_fields = "camelCase")]
enum Scroll {
    Page {
        direction: Direction,
    },
    Wheel {
        x: u16,
        y: u16,
        delta_x: i16,
        delta_y: i16,
    },
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Direction {
    Up,
    Down,
}

impl Input {
    fn check(v: &Value) -> Result<Uuid, Error> {
        let parsed: Self = serde_json::from_value(v.clone())?;
        let valid = match &parsed.operation {
            Action::Click { r#ref } => {
                download::valid_reference(r#ref)
                    || download::numbered_reference(r#ref, 'e')
            }
            Action::Type { r#ref, text, .. } => {
                (download::valid_reference(r#ref)
                    || download::numbered_reference(r#ref, 'f'))
                    && text.encode_utf16().count() <= 4000
                    && !text.contains('\0')
            }
            Action::Key {
                r#ref: Some(reference),
                key,
                modifiers,
            } => {
                download::numbered_reference(reference, 'f')
                    && matches!(
                        key.as_str(),
                        "BackSpace"
                            | "Delete"
                            | "Left"
                            | "Right"
                            | "Home"
                            | "End"
                            | "Tab"
                            | "Return"
                    )
                    && modifiers
                        .as_ref()
                        .is_none_or(|m| m.is_empty() || m.len() == 1 && m[0] == "shift")
            }
            Action::Scroll(Scroll::Page { .. }) => true,
            action => view_contract::input(&serde_json::to_value(action)?),
        };
        if !valid {
            return Err(Error::bad("Invalid browser input."));
        }
        Ok(parsed.observation_id)
    }
}
pub(crate) fn confirm_input(
    frame: &Value,
    input: &Value,
    manual_chat: bool,
) -> Result<(), Error> {
    let observation = Input::check(input)?;
    if frame["observationId"] != json!(observation) || frame.get("fileRequest").is_some()
    {
        return Err(expired());
    }
    let page = frame.get("pageOrigin").is_some();
    if frame["representation"] == "text" || page {
        if !manual_chat {
            return Err(expired());
        }
        let matches_field = input["ref"].as_str().is_some_and(|reference| {
            download::numbered_reference(reference, 'f')
                && frame["fillFields"].as_array().is_some_and(|fields| {
                    fields.iter().any(|field| field["ref"] == reference)
                })
        });
        if input["action"] == "type" && matches_field
            || input["action"] == "scroll"
                && input.get("direction").is_some_and(|dir| {
                    frame["pageScroll"]
                        .as_array()
                        .is_some_and(|allowed| allowed.contains(dir))
                })
        {
            return Ok(());
        }
        if !page {
            return Err(expired());
        }
        let on_image = |x: &Value, y: &Value| {
            x.as_u64()
                .zip(frame["width"].as_u64())
                .is_some_and(|(x, w)| x < w)
                && y.as_u64()
                    .zip(frame["height"].as_u64())
                    .is_some_and(|(y, h)| y < h)
        };
        let observed = match input["action"].as_str() {
            Some("click") => frame["refs"].as_array().is_some_and(|refs| {
                refs.iter().any(|e| {
                    e["ref"] == input["ref"]
                        && e["actions"]
                            .as_array()
                            .is_some_and(|a| a.contains(&input["action"]))
                })
            }),
            Some("key") => matches_field,
            Some("click_at") => {
                on_image(&input["x"], &input["y"])
                    && input.get("button").is_none_or(|b| b == "left")
                    && input.get("count").is_none_or(|n| n.as_u64() == Some(1))
            }
            Some("scroll") => on_image(&input["x"], &input["y"]),
            Some("drag") => {
                on_image(&input["x"], &input["y"])
                    && on_image(&input["toX"], &input["toY"])
            }
            _ => false,
        };
        return if observed { Ok(()) } else { Err(expired()) };
    }
    if input.get("direction").is_some()
        || input["action"] == "key" && input.get("ref").is_some()
    {
        return Err(expired());
    }
    if frame.get("downloadGrant").is_some()
        || input.get("ref").is_some_and(|reference| {
            !frame["refs"].as_array().is_some_and(|elements| {
                elements.iter().any(|element| {
                    element["ref"] == *reference
                        && element["actions"]
                            .as_array()
                            .is_some_and(|actions| actions.contains(&input["action"]))
                })
            })
        })
    {
        return Err(expired());
    }
    Ok(())
}
async fn current(
    tx: &mut Transaction<'_, Postgres>,
    principal: &RunPrincipal,
    id: Uuid,
    op: &str,
) -> Result<PgRow, Error> {
    let owner = principal.owner();
    grants::lock(tx, owner).await?;
    let row = grants::query(tx, owner, None, None, Some(principal.id()))
        .await?
        .into_iter()
        .find(|r| matches!(r.get::<String, _>("state").as_str(), "pending" | "active"))
        .ok_or_else(expired)?;
    if !row.try_get::<bool, _>("available")?
        || row.try_get::<Option<Uuid>, _>("run_lease")? != Some(principal.lease())
        || row.try_get::<String, _>("controller")? != "mira"
    {
        return Err(expired());
    }
    let receipt:Option<Uuid>=sqlx::query_scalar("SELECT t.id FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id WHERE t.id=$1 AND r.id=$2 AND t.tool=$3 AND t.state='running' AND r.manual AND r.state='running' AND NOT r.cancel_requested AND r.lease_token=$4 AND r.lease_expires_at>clock_timestamp() FOR SHARE OF t,r")
        .bind(id).bind(principal.id()).bind(op).bind(principal.lease()).fetch_optional(&mut **tx).await?;
    receipt.ok_or_else(expired)?;
    Ok(row)
}
async fn enqueue(
    pool: &PgPool,
    who: &RunPrincipal,
    id: Uuid,
    op: &str,
    input: Value,
) -> Result<Uuid, Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('mira:browser-command-capacity',0))").execute(&mut *tx).await?;
    let row = current(&mut tx, who, id, op).await?;
    let access = row.try_get("id")?;
    let policy: Value = row.try_get("policy")?;
    let scope = policy["origins"]
        .as_array()
        .filter(|v| v.len() == 1)
        .and_then(|v| v[0].as_str())
        .ok_or_else(expired)?;
    let frame = async |tx: &mut PgConnection| -> Result<Value, Error> {
        sqlx::query_scalar::<_,Option<Value>>("SELECT frame FROM mira_browser_consoles WHERE access_id=$1 AND controller='mira' AND frame_at>clock_timestamp()-interval '10 seconds' FOR UPDATE").bind(access).fetch_optional(tx).await?.flatten().ok_or_else(expired)
    };
    let payload = match op {
        "mira_browser_observe" => {
            let _: Empty = serde_json::from_value(input)?;
            json!({"method":"observe"})
        }
        "mira_browser_tabs" => {
            let tab: Tab = serde_json::from_value(input)?;
            if let Tab::Open { url } = &tab {
                reserve::checked_url(url, scope)?;
            }
            json!({"method":"tabs","input":tab})
        }
        "mira_browser_navigate" => {
            let n: Navigate = serde_json::from_value(input)?;
            json!({"method":"navigate","url":reserve::checked_url(&n.url,scope)?.as_str()})
        }
        "mira_browser_input" if row.try_get::<String, _>("mode")? == "control" => {
            confirm_input(&frame(&mut tx).await?, &input, row.try_get("manual_chat")?)?;
            json!({"method":"act","input":input})
        }
        "mira_browser_download" if row.try_get::<String, _>("mode")? == "control" => {
            let d: Download = serde_json::from_value(input)?;
            if !download::valid_name(d.name.trim()) {
                return Err(Error::bad("Choose a file name without a path."));
            }
            let permission:Option<(String,Uuid)>=sqlx::query_as("SELECT download_origin,download_approval FROM mira_browser_access WHERE id=$1 AND download_origin IS NOT NULL AND download_approval IS NOT NULL").bind(access).fetch_optional(&mut *tx).await?;
            let (origin, approval) = permission.ok_or_else(|| {
                Error::forbidden(
                    "Allow this website to supply chat attachments in the browser menu.",
                )
            })?;
            let element = json!({"observationId":d.observation_id,"ref":d.reference});
            let seen = frame(&mut tx).await?;
            if let Some(grant) = seen.get("downloadGrant")
                && grant != &json!({"origin":origin,"approval":approval})
            {
                return Err(expired());
            }
            commands::confirm_element(
                &seen,
                &policy,
                &origin,
                &serde_json::from_value(element.clone())?,
                "download",
            )?;
            json!({"method":"save_attachment","input":element,"name":d.name.trim(),"origin":origin,"approval":approval})
        }
        _ => return Err(expired()),
    };
    let limits:bool=sqlx::query_scalar("SELECT (SELECT count(*) FROM mira_browser_commands WHERE state IN ('queued','claimed','completed'))<32 AND (SELECT count(*) FROM mira_browser_commands WHERE access_id=$1 AND run_id=$2)<64 AND NOT EXISTS(SELECT FROM mira_browser_commands WHERE access_id=$1 AND state IN ('queued','claimed','completed'))").bind(access).bind(who.id()).fetch_one(&mut *tx).await?;
    if !limits {
        return Err(Error::conflict(
            "The browser is busy or has reached its command limit.",
        ));
    }
    sqlx::query("WITH t AS MATERIALIZED(SELECT clock_timestamp() AS ts) INSERT INTO mira_browser_commands(id,owner,access_id,run_id,run_lease,method,payload,created_at,expires_at) SELECT $1,$2,$3,$4,$5,$6,$7,ts,ts+interval '100 seconds' FROM t")
        .bind(id).bind(who.owner()).bind(access).bind(who.id()).bind(who.lease()).bind(payload["method"].as_str()).bind(&payload).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(access)
}
async fn consume(
    pool: &PgPool,
    who: &RunPrincipal,
    access: Uuid,
    id: Uuid,
    op: &str,
) -> Result<Value, Error> {
    loop {
        let mut tx = pool.begin().await?;
        if current(&mut tx, who, id, op)
            .await?
            .try_get::<Uuid, _>("id")?
            != access
        {
            return Err(expired());
        }
        let row=sqlx::query("SELECT c.state,c.result,EXISTS(SELECT FROM mira_browser_processes p WHERE p.id=c.process_id AND p.access_id=c.access_id AND p.lease_token=c.process_token AND p.state='active' AND p.lease_expires_at>clock_timestamp()) AS live FROM mira_browser_commands c WHERE c.id=$1 AND c.access_id=$2 AND c.run_id=$3 AND c.run_lease=$4 AND c.expires_at>clock_timestamp() FOR UPDATE")
            .bind(id).bind(access).bind(who.id()).bind(who.lease()).fetch_optional(&mut *tx).await?.ok_or_else(expired)?;
        match row.try_get::<String, _>("state")?.as_str() {
            "queued" => {}
            "claimed" if row.try_get::<bool, _>("live")? => {}
            "completed" if row.try_get::<bool, _>("live")? => {
                let result: Value = row.try_get("result")?;
                let n=sqlx::query("UPDATE mira_browser_commands SET state='consumed',result=NULL,finished_at=clock_timestamp() WHERE id=$1 AND state='completed' AND expires_at>clock_timestamp()").bind(id).execute(&mut *tx).await?;
                if n.rows_affected() != 1 {
                    return Err(expired());
                }
                tx.commit().await?;
                return Ok(result);
            }
            _ => return Err(expired()),
        }
        tx.commit().await?;
        sleep(Duration::from_millis(160)).await;
    }
}
pub(crate) async fn call(
    pool: &PgPool,
    who: &RunPrincipal,
    id: Uuid,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    if op == "mira_browser_wait" {
        return super::readiness::wait(pool, who, id, serde_json::from_value(input)?)
            .await;
    }
    let access = enqueue(pool, who, id, op, input).await?;
    let result = timeout(Duration::from_secs(100), consume(pool, who, access, id, op))
        .await
        .map_err(|_| expired())
        .and_then(|r| r);
    if result.is_err() {
        let mut tx = pool.begin().await?;
        grants::lock(&mut tx, who.owner()).await?;
        let owned:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM mira_browser_commands c JOIN mira_browser_access g ON g.id=c.access_id WHERE c.id=$1 AND g.run_id=$2 AND g.run_lease=$3 AND c.state IN ('queued','claimed','completed'))").bind(id).bind(who.id()).bind(who.lease()).fetch_one(&mut *tx).await?;
        if owned {
            grants::stop(&mut tx, who.owner(), access).await?;
        }
        tx.commit().await?;
    }
    result
}
