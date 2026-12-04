use super::{Configured, Target, env_value};
use crate::{Error, ops::http};
use reqwest::{
    Client, Method, RequestBuilder,
    header::{AUTHORIZATION, HeaderValue},
};
use serde::Deserialize;
use serde_json::Value;

mod sandbox;
mod toolbox;
pub(super) use toolbox::Scope;
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Purpose {
    Execute,
    Cleanup,
}

const ORIGIN: &str = "https://api.daytona.com";

pub(super) struct Provider<'a> {
    target: &'a Target,
    client: &'static Client,
    key: HeaderValue,
}

#[derive(Deserialize)]
struct Key {
    project_id: String,
    context: Organization,
    project_permissions: Vec<String>,
    revoked_at: Option<String>,
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
}
#[derive(Deserialize)]
struct Organization {
    org_id: String,
}

pub(super) fn invalid() -> Error {
    Error::precondition(
        "Daytona could not verify the selected project, image or resource.",
    )
}
impl<'a> Provider<'a> {
    pub(super) fn new(config: &'a Configured) -> Result<Self, Error> {
        let key = env_value("HOMELAB_MIRA_DAYTONA_API_KEY")
            .filter(|key| {
                (20..=2048).contains(&key.len())
                    && key.bytes().all(|b| b.is_ascii_graphic())
            })
            .ok_or_else(|| {
                Error::precondition("A dedicated Daytona project key is required.")
            })?;
        if config.target.project_id.is_none() {
            return Err(invalid());
        }
        let mut key =
            HeaderValue::from_str(&format!("Bearer {key}")).map_err(|_| invalid())?;
        key.set_sensitive(true);
        let client = http::client()?;
        Ok(Self {
            target: &config.target,
            client,
            key,
        })
    }
    pub(super) fn for_original<'b>(
        &self,
        target: &'b Target,
    ) -> Result<Provider<'b>, Error> {
        if target.owner != self.target.owner
            || target.project_id != self.target.project_id
            || target.organization_id != self.target.organization_id
        {
            return Err(invalid());
        }
        Ok(Provider {
            target,
            client: self.client,
            key: self.key.clone(),
        })
    }
    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.client
            .request(method, format!("{ORIGIN}{path}"))
            .header(AUTHORIZATION, self.key.clone())
            .header("Accept", "application/json")
            .header("X-Daytona-Region", &self.target.target)
    }
    async fn read<T: serde::de::DeserializeOwned>(
        &self,
        req: RequestBuilder,
    ) -> Result<T, Error> {
        let response = req.send().await.map_err(|_| invalid())?;
        if matches!(response.status().as_u16(), 401 | 403) {
            return Err(Error::precondition(
                "Daytona refused the configured project credential or permissions.",
            ));
        }
        http::decode(response, 256 * 1024)
            .await
            .map_err(|_| invalid())
    }
    async fn authorize(&self, purpose: Purpose) -> Result<(), Error> {
        let key: Key = self
            .read(self.request(Method::GET, "/api-keys/current"))
            .await?;
        let current = self.target;
        if current.project_id.as_deref() != Some(&key.project_id)
            || key.context.org_id != current.organization_id
            || key.revoked_at.is_some()
            || key
                .expires_at
                .is_some_and(|date| date <= chrono::Utc::now())
            || ["read:sandboxes", "delete:sandboxes"]
                .into_iter()
                .chain(
                    ["read:images", "write:sandboxes"]
                        .into_iter()
                        .filter(|_| purpose == Purpose::Execute),
                )
                .any(|permission| {
                    !key.project_permissions.iter().any(|p| p == permission)
                })
        {
            return Err(Error::precondition(
                "The Daytona key does not match the configured project, owner or permissions.",
            ));
        }
        if purpose == Purpose::Cleanup {
            return Ok(());
        }
        let summary: Value = self
            .read(self.request(Method::GET, "/migration/v0/summary"))
            .await?;
        if summary["personal"] != true {
            return Err(Error::precondition(
                "Daytona could not confirm a single-owner organization.",
            ));
        }
        Ok(())
    }
    pub(super) async fn preflight(&self) -> Result<(), Error> {
        self.authorize(Purpose::Execute).await?;
        let t = self.target;
        let image: Value = if let Some(platform) = &t.platform_image {
            let found: Value = self
                .read(self.request(Method::GET, "/images/search").query(&[
                    ("platform", "true"),
                    ("q", t.snapshot_id.as_str()),
                    ("limit", "2"),
                ]))
                .await?;
            let [image] = found["images"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
            else {
                return Err(invalid());
            };
            if found["total"] != 1
                || !found["next_cursor"].is_null()
                || image["platform"] != true
                || image["source"]["type"] != "registry"
                || image["source"]["ref"] != platform.source
            {
                return Err(invalid());
            }
            image.clone()
        } else {
            let image: Value = self
                .read(self.request(Method::GET, &format!("/images/{}", t.snapshot_id)))
                .await?;
            if image["platform"] != false {
                return Err(invalid());
            }
            image
        };
        if image["id"] != t.snapshot_id
            || image["class"] != "linux"
            || image["status"] != "ready"
            || image["deprecated"] != false
            || image["format_outdated"] != false
        {
            return Err(invalid());
        }
        Ok(())
    }
}
