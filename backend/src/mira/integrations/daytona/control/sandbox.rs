use super::{Provider, Purpose, invalid};
use crate::Error;
use reqwest::{Method, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Deserialize)]
pub(in crate::mira::integrations::daytona) struct Sandbox {
    pub id: String,
    name: String,
    labels: BTreeMap<String, String>,
    pub status: String,
    #[serde(flatten)]
    settings: BTreeMap<String, Value>,
}
impl Sandbox {
    pub(in crate::mira::integrations::daytona) fn ready(
        &self,
        target: &super::Target,
    ) -> bool {
        let value = |key: &str| self.settings.get(key).unwrap_or(&Value::Null);
        let limits = |key, maximum, expected| {
            value(key).as_u64() == Some(expected)
                && (value(maximum).is_null() || value(maximum) == value(key))
        };
        matches!(self.status.as_str(), "running" | "started")
            && value("class") == "linux"
            && value("region_id").as_str() == Some(&target.target)
            && value("image")["id"].as_str() == Some(&target.snapshot_id)
            && (target.platform_image.is_none() || value("user") == "nobody")
            && value("cpu") == 4
            && value("cores_max") == 4
            && limits("memory_mib", "memory_max_mib", 8192)
            && limits("disk_mib", "disk_max_mib", 10240)
            && (value("persistent").is_null() || value("persistent") == false)
            && value("port_map").as_array().is_some_and(Vec::is_empty)
            && value("lifecycle_policy")["idle_expiry_seconds"] == 300
            && value("lifecycle_policy")["on_idle_timeout"] == "delete"
    }
    pub(in crate::mira::integrations::daytona) fn access(
        &self,
    ) -> Result<(url::Url, chrono::DateTime<chrono::Utc>), Error> {
        let deadline = self
            .settings
            .get("lifecycle_policy")
            .and_then(|v| v["idle_timeout_at"].as_str())
            .and_then(|s| s.parse::<chrono::DateTime<chrono::Utc>>().ok())
            .ok_or_else(invalid)?;
        let proxy = self
            .settings
            .get("toolbox_proxy_url")
            .and_then(Value::as_str)
            .ok_or_else(invalid)?;
        let url = url::Url::parse(proxy).map_err(|_| invalid())?;
        let host = url
            .host_str()
            .and_then(|s| s.strip_prefix("proxy."))
            .and_then(|s| s.strip_suffix(".daytona.app"));
        if url.scheme() != "https"
            || !host.is_some_and(|s| {
                s.split('.').all(|part| {
                    !part.is_empty()
                        && part.bytes().all(|c| {
                            c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'
                        })
                })
            })
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || url.path() != "/toolbox"
            || deadline <= chrono::Utc::now() + chrono::Duration::seconds(30)
        {
            return Err(invalid());
        }
        Ok((url, deadline))
    }
}
fn sandbox_id(id: &str) -> bool {
    id.strip_prefix("sbx_").is_some_and(|s| {
        (1..=180).contains(&s.len())
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    })
}

impl Provider<'_> {
    /// Preflight and durable authorization must precede this nonreplayable request.
    pub(in crate::mira::integrations::daytona) async fn create(
        &self,
        id: Uuid,
        name: &str,
        hash: &str,
    ) -> Result<String, Error> {
        let target = self.target;
        let mut spec = json!({"name":name,"idempotency_key":id,"image":target.snapshot_id,"region_id":target.target,"wait_seconds":0,
            "cpu":4,"cores_max":4,"memory_mib":8192,"memory_max_mib":8192,"disk_mib":10240,"disk_max_mib":10240,
            "env":{},"volumes":[],"ports":[],"secrets":[],"labels":{"name":name,"homelab.binding":hash,"homelab.attempt":id},
            "lifecycle_policy":{"idle_expiry_seconds":300,"on_idle_timeout":"delete"}});
        if target.platform_image.is_some() {
            spec["user"] = json!("nobody");
            spec["cpu_arch"] = json!("amd64");
        }
        let ack: Value = self
            .read(self.request(Method::POST, "/sandboxes").json(&spec))
            .await?;
        let id = ack["id"]
            .as_str()
            .filter(|s| sandbox_id(s))
            .ok_or_else(invalid)?;
        if ack["name"] != name {
            return Err(invalid());
        }
        Ok(id.into())
    }
    pub(in crate::mira::integrations::daytona) async fn reset_idle(
        &self,
        sandbox: &Sandbox,
    ) -> Result<(), Error> {
        self.read::<Value>(self.request(
            Method::POST,
            &format!("/sandboxes/{}/reset-idle-timer", sandbox.id),
        ))
        .await?;
        Ok(())
    }
    /// Unknown create acknowledgements are resolved by the original immutable labels.
    pub(in crate::mira::integrations::daytona) async fn inspect(
        &self,
        job: Uuid,
        name: &str,
        hash: &str,
        known: Option<&str>,
        purpose: Purpose,
    ) -> Result<Option<Sandbox>, Error> {
        self.authorize(purpose).await?;
        let attempt = job.to_string();
        let id = match known {
            Some(id) => id.to_owned(),
            None => {
                let labels = json!({"name":name, "homelab.binding":hash, "homelab.attempt":attempt}).to_string();
                let data: Value = self
                    .read(
                        self.request(Method::GET, "/sandboxes/search")
                            .query(&[("labels", labels.as_str()), ("limit", "2")]),
                    )
                    .await?;
                if !data["next_cursor"].is_null() {
                    return Err(invalid());
                }
                match data["sandboxes"].as_array().ok_or_else(invalid)?.as_slice() {
                    [] => return Ok(None),
                    [item] => item["id"].as_str().ok_or_else(invalid)?.to_owned(),
                    _ => return Err(invalid()),
                }
            }
        };
        if !sandbox_id(&id) {
            return Err(invalid());
        }
        let response = self
            .request(Method::GET, &format!("/sandboxes/{id}"))
            .send()
            .await
            .map_err(|_| invalid())?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let s: Sandbox = crate::ops::http::decode(response, 256 * 1024)
            .await
            .map_err(|_| invalid())?;
        if s.id != id
            || s.name != name
            || s.labels.get("name").map(String::as_str) != Some(name)
            || s.labels.get("homelab.binding").map(String::as_str) != Some(hash)
            || s.labels.get("homelab.attempt") != Some(&attempt)
            || s.status.is_empty()
        {
            return Err(invalid());
        }
        Ok(Some(s))
    }

    /// The caller must persist deletion intent for this verified resource first.
    pub(in crate::mira::integrations::daytona) async fn remove(
        &self,
        sandbox: &Sandbox,
    ) -> Result<(), Error> {
        let response = self
            .request(Method::DELETE, &format!("/sandboxes/{}", sandbox.id))
            .send()
            .await
            .map_err(|_| invalid())?;
        if !response.status().is_success() && response.status() != StatusCode::NOT_FOUND {
            return Err(invalid());
        }
        Ok(())
    }
}
