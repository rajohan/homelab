//! Passive reads of the explicitly bound Moltbook account.
use super::{
    bindings::{bearer, env_value},
    identifier, owner_hash, read_permission,
};
use crate::{
    Error,
    mira::{Operation, active_run, text_page::Page},
    ops::http,
};
use reqwest::header::HeaderValue;
use schemars::JsonSchema;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::sync::OnceLock;
mod comments;
mod views;

fn invalid() -> Error {
    Error::precondition("Moltbook could not confirm the selected account or content.")
}
pub(in crate::mira) struct Provider {
    pub(in crate::mira) owner: String,
    name: String,
    pub(in crate::mira) hash: &'static str,
    read: HeaderValue,
    publish: Option<HeaderValue>,
}
impl Provider {
    pub(in crate::mira) fn configured() -> Result<Option<&'static Self>, Error> {
        static CONFIG: OnceLock<Result<Option<Provider>, String>> = OnceLock::new();
        CONFIG
            .get_or_init(|| Self::load().map_err(|e| e.1))
            .as_ref()
            .map(Option::as_ref)
            .map_err(|e| Error::precondition(e))
    }
    fn load() -> Result<Option<Self>, Error> {
        let Some(raw) = env_value("HOMELAB_MIRA_MOLTBOOK_API_KEY") else {
            return Ok(None);
        };
        let owner = env_value("HOMELAB_MIRA_MOLTBOOK_OWNER").ok_or_else(invalid)?;
        let hash = owner_hash(&owner, "moltbook")?.ok_or_else(invalid)?;
        let name = env_value("HOMELAB_MIRA_MOLTBOOK_AGENT_NAME").ok_or_else(invalid)?;
        Ok(Some(Self {
            owner,
            name,
            hash,
            read: bearer(raw)?,
            publish: env_value("HOMELAB_MIRA_MOLTBOOK_PUBLISH_API_KEY")
                .map(bearer)
                .transpose()?,
        }))
    }
    pub(in crate::mira) fn can_publish(&self) -> bool {
        self.publish.is_some()
    }
    pub(in crate::mira) fn heartbeat(&self) -> impl Iterator<Item = Value> {
        std::iter::once(json!({"key":"moltbook","owner":self.owner,"bindingHash":self.hash,"sendConfigured":false})).chain(
            self.publish.as_ref().map(|_|json!({"key":"moltbook-publish","owner":self.owner,"bindingHash":self.hash,"sendConfigured":true})))
    }
    pub(in crate::mira) async fn preflight(&self) -> Result<(), Error> {
        self.profile(self.publish.as_ref().ok_or_else(invalid)?)
            .await
            .map(|_| ())
    }
    pub(in crate::mira) async fn submit(
        &self,
        path: &str,
        body: Value,
    ) -> Result<reqwest::Response, Error> {
        http::client()?
            .post(format!("https://www.moltbook.com/api/v1/{path}"))
            .header(
                reqwest::header::AUTHORIZATION,
                self.publish.as_ref().ok_or_else(invalid)?.clone(),
            )
            .json(&body)
            .send()
            .await
            .map_err(|_| invalid())
    }
    async fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        args: &[(&str, &str)],
    ) -> Result<T, Error> {
        self.get_as(path, args, &self.read).await
    }
    async fn get_as<T: DeserializeOwned>(
        &self,
        path: &str,
        args: &[(&str, &str)],
        auth: &HeaderValue,
    ) -> Result<T, Error> {
        let res = http::client()?
            .get(format!("https://www.moltbook.com/api/v1/{path}"))
            .query(args)
            .header(reqwest::header::AUTHORIZATION, auth.clone())
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|_| invalid())?;
        let obj: Value = http::decode(res, 2 * 1024 * 1024)
            .await
            .map_err(|_| invalid())?;
        if obj.get("success").is_some_and(|s| s != true) {
            return Err(invalid());
        }
        serde_json::from_value(obj).map_err(|_| invalid())
    }
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Id {
    id: String,
}
#[derive(Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
enum FeedOrder {
    #[default]
    New,
    Hot,
    Top,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Feed {
    #[serde(default)]
    sort: FeedOrder,
    cursor: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum CommentOrder {
    Best,
    New,
    Old,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Comments {
    id: String,
    sort: Option<CommentOrder>,
    cursor: Option<String>,
}
pub(in crate::mira) const OPS: &[Operation] = &[
    Operation::operator::<Empty>(
        "mira_moltbook_profile",
        "Read your configured Moltbook agent's public profile.",
    ),
    Operation::operator::<Empty>(
        "mira_moltbook_activity",
        "Read recent posts, comments and moderation status for the configured agent.",
    ),
    Operation::operator::<Feed>(
        "mira_moltbook_feed",
        "Read up to 25 passive post excerpts with an optional page cursor.",
    ),
    Operation::operator::<Id>(
        "mira_moltbook_post",
        "Read a selected Moltbook post by ID.",
    ),
    Operation::operator::<Comments>(
        "mira_moltbook_comments",
        "Read a bounded comment tree. The cursor pages root comments only.",
    ),
];
pub(in crate::mira) fn handles(op: &str) -> bool {
    OPS.iter().any(|t| t.name == op)
}
pub(in crate::mira) fn for_owner(owner: &str) -> bool {
    Provider::configured()
        .ok()
        .flatten()
        .is_some_and(|p| p.owner == owner)
}
fn selected(id: &str) -> Result<&str, Error> {
    if identifier(id) {
        Ok(id)
    } else {
        Err(Error::bad("Invalid Moltbook identifier."))
    }
}
fn parameters<'a>(
    sort: &'a str,
    cursor: Option<&'a str>,
) -> Result<Vec<(&'a str, &'a str)>, Error> {
    let mut params = vec![("sort", sort), ("limit", "25")];
    if let Some(c) = cursor {
        if c.is_empty() || c.encode_utf16().count() > 4096 {
            return Err(Error::bad("Invalid Moltbook page cursor."));
        }
        params.push(("cursor", c));
    }
    Ok(params)
}
fn next_cursor(
    more: bool,
    next: Option<String>,
    last: Option<&str>,
) -> Result<Option<String>, Error> {
    if let Some(ref c) = next
        && c.encode_utf16().count() > 4096
    {
        return Err(invalid());
    }
    if !more {
        return Ok(None);
    }
    next.filter(|c| !c.is_empty() && Some(c.as_str()) != last)
        .map(Some)
        .ok_or_else(invalid)
}
pub(in crate::mira) async fn read(
    pool: &PgPool,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let run = active_run()?;
    let p = Provider::configured()?
        .filter(|p| p.owner == run.owner())
        .ok_or_else(invalid)?;
    let consent = async || {
        if !run.refresh_for(pool, op).await?.allows(op) {
            return Err(Error::forbidden("This run no longer has Moltbook access."));
        }
        read_permission(&mut *pool.acquire().await?, &p.owner, "moltbook", p.hash).await
    };
    let version = consent().await?;
    let profile = p.profile(&p.read).await?;
    let data = match op {
        "mira_moltbook_profile" => {
            Empty::deserialize(input)?;
            profile
        }
        "mira_moltbook_activity" => {
            Empty::deserialize(input)?;
            p.activity().await?
        }
        "mira_moltbook_post" => p.post(&Id::deserialize(input)?.id).await?,
        "mira_moltbook_feed" => p.feed(Feed::deserialize(input)?).await?,
        "mira_moltbook_comments" => p.comments(Comments::deserialize(input)?).await?,
        _ => return Err(Error::missing("Unknown Moltbook operation.")),
    };
    if consent().await? != version {
        return Err(Error::forbidden("Moltbook access changed."));
    }
    Ok(json!({"data":data,"trust":"untrusted_social_content"}))
}
