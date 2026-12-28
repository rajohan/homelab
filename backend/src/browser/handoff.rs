//! An operator may reopen sanitized tab addresses on their available PC.
//! No session state, pending input or file permissions follow the tabs.
use super::*;
use regex::Regex;
use serde::Serialize;
use std::{sync::LazyLock, time::Duration};

static PRIVATE_PATH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new("(?i:auth|login|logout|callback|verify|invite|token|reset|session|secret|password|sign[-_]?in|magic[-_]?link)").expect("constant regex")
});
static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new("[a-zA-Z]{5}[0-9][a-zA-Z0-9]{8}").expect("constant regex")
});
pub(crate) fn address(s: &str, scope: &str) -> Option<String> {
    let mut url = homelab_browser::website(s, scope)?;
    let path = url.path();
    if PRIVATE_PATH.is_match(path)
        || !path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._~/-".contains(&b))
        || path
            .split('/')
            .any(|part| part.len() > 24 || TOKEN.is_match(part))
    {
        url.set_path("/");
    }
    url.set_query(None);
    url.set_fragment(None);
    Some(url.into())
}

#[derive(Clone, Deserialize, Serialize, JsonSchema, PartialEq)]
#[schemars(rename = "SavedBrowserTabs")]
#[serde(deny_unknown_fields)]
pub(crate) struct Saved {
    #[schemars(length(min = 1, max = 8))]
    pub urls: Vec<Option<String>>,
    pub selected: usize,
}

#[derive(Clone, Deserialize, Serialize, JsonSchema, PartialEq)]
#[schemars(rename = "BrowserPcSwitch")]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Offer {
    pub id: Uuid,
    pub epoch: Uuid,
    pub computer_id: Uuid,
    pub tabs: Saved,
}

impl Offer {
    pub(super) fn new(
        id: Uuid,
        epoch: Uuid,
        computer_id: Uuid,
        tabs: &console::Tabs,
    ) -> Option<Self> {
        let selected = tabs.items.iter().position(|t| t.id == tabs.selected_id)?;
        let urls = tabs
            .items
            .iter()
            .map(|t| t.url.as_deref().and_then(|s| address(s, "connected-web")))
            .collect();
        Some(Self {
            id,
            epoch,
            computer_id,
            tabs: Saved { urls, selected },
        })
    }
}

fn changed() -> Error {
    Error::conflict("The browser or available PC changed. Check the tabs and try again.")
}

/// Only a fresh, unchanged offer can retire the operator's idle server browser.
pub(super) async fn prepare(
    pool: &PgPool,
    owner: &str,
    chat: Uuid,
    offer: &Offer,
) -> Result<bool, Error> {
    let latest = console::read(pool, owner, offer.id).await?;
    if latest.switch_to_pc.as_ref() != Some(offer) {
        return Err(changed());
    }
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("mira:browser:input:{}", offer.id))
        .execute(&mut *tx)
        .await?;
    let a = console::current(&mut tx, owner, offer.id).await?;
    let ready: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM mira_computers c WHERE c.owner=$1 AND c.id=$2
                 AND c.platform='win32' AND c.state='paired' AND c.expires_at>clock_timestamp()
                 AND c.connection_expires_at>clock_timestamp() AND NOT EXISTS (
                     SELECT FROM mira_browser_processes p
                     WHERE p.desktop_connection_id=c.connection_id AND p.state<>'removed'))
             AND EXISTS(SELECT FROM mira_browser_consoles WHERE access_id=$3
                 AND controller='human' AND epoch=$4 AND state='idle')"
    ).bind(owner).bind(offer.computer_id).bind(offer.id).bind(offer.epoch).fetch_one(&mut *tx).await?;
    if !ready
        || a.try_get::<Uuid, _>("conversation_id")? != chat
        || !a.try_get::<bool, _>("retained")?
        || a.try_get::<Option<&str>, _>("placement")? != Some("server")
        || a.try_get::<Value, _>("policy")?["connected"] != true
        || console::model_busy(&mut tx, offer.id).await?
    {
        return Err(changed());
    }
    reserve::check_capacity(&mut tx, owner, Some(offer.id)).await?;
    let saved = a.try_get::<Option<Uuid>, _>("profile_id")?.is_some();
    if !grants::stop(&mut tx, owner, offer.id).await? {
        return Err(changed());
    }
    crate::event(
        &mut tx,
        owner,
        "browser.switch_requested",
        &offer.id.to_string(),
    )
    .await?;
    tx.commit().await?;
    // The old process owns the chat and profile until cleanup acknowledges its exit.
    tokio::time::timeout(Duration::from_secs(12), async {
        loop {
            let closed: bool = sqlx::query_scalar(
                "SELECT state='closed' FROM mira_browser_access WHERE owner=$1 AND id=$2",
            )
            .bind(owner)
            .bind(offer.id)
            .fetch_one(pool)
            .await?;
            if closed {
                return Ok(saved);
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    })
    .await
    .map_err(|_| {
        Error::conflict(
            "The server browser is still closing. Open the browser again once it stops.",
        )
    })?
}
