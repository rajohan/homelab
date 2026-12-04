//! Fixed-account website metadata. Operator and provider credentials stay in the executor.
use super::{
    bindings::{bearer, env_value},
    owner_hash,
};
use crate::{
    Error,
    mira::{Operation, active_run},
    ops::http,
};
use reqwest::{Method, RequestBuilder, header::HeaderValue};
use schemars::JsonSchema;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::sync::OnceLock;
mod metadata;
pub(in crate::mira) use metadata::valid_slug;

pub(in crate::mira) struct Provider {
    pub(in crate::mira) owner: String,
    pub(in crate::mira) account: String,
    pub(in crate::mira) binding: &'static str,
    read_key: HeaderValue,
    pub(in crate::mira) publish_key: Option<HeaderValue>,
}
fn invalid() -> Error {
    Error::precondition("here.now could not confirm the requested account or site.")
}
fn paused() -> Error {
    Error::forbidden("here.now is paused or the run no longer has access.")
}
impl Provider {
    pub(in crate::mira) fn configured() -> Result<Option<&'static Self>, Error> {
        static CONFIG: OnceLock<Result<Option<Provider>, String>> = OnceLock::new();
        CONFIG
            .get_or_init(|| Self::load().map_err(|err| err.1))
            .as_ref()
            .map(Option::as_ref)
            .map_err(|e| Error::precondition(e))
    }
    fn load() -> Result<Option<Self>, Error> {
        let read = env_value("HOMELAB_MIRA_HERENOW_API_KEY");
        let publish = env_value("HOMELAB_MIRA_HERENOW_PUBLISH_API_KEY");
        if read.is_none() && publish.is_none() {
            return Ok(None);
        }
        let owner = env_value("HOMELAB_MIRA_HERENOW_OWNER").ok_or_else(invalid)?;
        let binding = owner_hash(&owner, "here-now")?.ok_or_else(invalid)?;
        Ok(Some(Self {
            owner,
            binding,
            account: env_value("HOMELAB_MIRA_HERENOW_ACCOUNT_ID").ok_or_else(invalid)?,
            read_key: bearer(read.ok_or_else(invalid)?)?,
            publish_key: publish.map(bearer).transpose()?,
        }))
    }
    pub(in crate::mira) fn heartbeat(&self) -> Value {
        json!({"key":"here-now","owner":self.owner,"bindingHash":self.binding,"sendConfigured":self.publish_key.is_some()})
    }
    pub(in crate::mira) fn request(
        &self,
        method: Method,
        path: &str,
        auth: &HeaderValue,
    ) -> Result<RequestBuilder, Error> {
        Ok(http::client()?
            .request(method, format!("https://here.now/api/v1/{path}"))
            .header(reqwest::header::AUTHORIZATION, auth.clone())
            .header("X-HereNow-Account", &self.account)
            .header("X-HereNow-Client", "homelab/mira")
            .header("Accept", "application/json"))
    }
    async fn get<T: DeserializeOwned>(
        &self,
        key: &HeaderValue,
        path: &str,
        max: usize,
    ) -> Result<T, Error> {
        let response = self
            .request(Method::GET, path, key)?
            .send()
            .await
            .map_err(|_| invalid())?;
        http::decode(response, max).await.map_err(|_| invalid())
    }
    async fn consent(&self, pool: &PgPool) -> Result<i32, Error> {
        super::read_permission(
            &mut *pool.acquire().await?,
            &self.owner,
            "here-now",
            self.binding,
        )
        .await
    }
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Slug {
    slug: String,
}

pub(in crate::mira) const OPS: &[Operation] = &[
    Operation::operator::<Empty>(
        "mira_herenow_account",
        "Read your selected here.now account and role.",
    ),
    Operation::operator::<Empty>(
        "mira_herenow_sites",
        "List up to fifty owned websites and their current versions.",
    ),
    Operation::operator::<Slug>(
        "mira_herenow_site",
        "Inspect an owned site's version, file manifest and sharing settings.",
    ),
];
pub(in crate::mira) fn handles(op: &str) -> bool {
    OPS.iter().any(|item| item.name == op)
}
pub(in crate::mira) fn for_owner(owner: &str) -> bool {
    Provider::configured()
        .ok()
        .flatten()
        .is_some_and(|p| p.owner == owner)
}
pub(in crate::mira) async fn read(
    pool: &PgPool,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let run = active_run()?;
    let provider = Provider::configured()?
        .filter(|p| p.owner == run.owner())
        .ok_or_else(paused)?;
    let access = async || {
        if !run.refresh_for(pool, op).await?.allows(op) {
            return Err(paused());
        }
        provider.consent(pool).await
    };
    let version = access().await?;
    let slug = if op == "mira_herenow_site" {
        let slug = serde_json::from_value::<Slug>(input)?.slug;
        if !metadata::valid_slug(&slug) {
            return Err(Error::bad("Invalid here.now site name."));
        }
        Some(slug)
    } else {
        serde_json::from_value::<Empty>(input)?;
        None
    };
    let account = provider.account(&provider.read_key).await?;
    let data = match (op, slug) {
        ("mira_herenow_account", _) => serde_json::to_value(account)?,
        ("mira_herenow_sites", _) => provider.sites(&provider.read_key).await?,
        ("mira_herenow_site", Some(slug)) => {
            provider.site(&provider.read_key, &slug).await?
        }
        _ => return Err(Error::missing("Unknown here.now operation.")),
    };
    if access().await? != version {
        return Err(paused());
    }
    Ok(json!({"data":data,"trust":"untrusted_site_metadata"}))
}
