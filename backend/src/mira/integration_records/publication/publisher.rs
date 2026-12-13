use super::{outbox::Attempt, *};
use crate::{mira::integrations::herenow::valid_slug, ops::http};
use reqwest::{Method, header::HeaderValue};
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use url::Url;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Ownership {
    request_auth: String,
    ownership: String,
    account_id: String,
    persistence: String,
    #[serde(deserialize_with = "Option::deserialize")]
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
    state: String,
}
impl Ownership {
    fn matches(&self, account: &str) -> bool {
        self.request_auth == "api_key"
            && matches!(self.ownership.as_str(), "personal" | "workspace")
            && self.account_id == account
            && matches!(self.persistence.as_str(), "permanent" | "expiring")
            && matches!(self.state.as_str(), "pending" | "live")
    }
}
#[derive(Deserialize)]
struct Upload {
    path: String,
    method: String,
    url: String,
    headers: BTreeMap<String, String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Plan {
    version_id: String,
    uploads: Vec<Upload>,
    #[serde(default)]
    skipped: Vec<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Staged {
    slug: String,
    is_live: bool,
    requires_finalize: bool,
    publish_status: Ownership,
    upload: Plan,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Final {
    success: bool,
    slug: String,
    current_version_id: String,
    #[serde(default)]
    unchanged: bool,
    publish_status: Ownership,
}
fn invalid() -> Error {
    Error::precondition(
        "The approved website or its provider receipt could not be verified.",
    )
}
fn normalized(s: &str) -> String {
    s.split(';')
        .map(|s| s.trim().to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(";")
}
impl Upload {
    fn target(&self, files: &[File]) -> Result<(Url, usize), Error> {
        let idx = files
            .iter()
            .position(|f| f.selection.path == self.path)
            .ok_or_else(invalid)?;
        if self.method != "PUT"
            || self.url.len() > 8192
            || self.headers.len() > 1
            || self.headers.iter().any(|(name, value)| {
                !name.eq_ignore_ascii_case("content-type")
                    || normalized(value) != normalized(&files[idx].media_type)
            })
        {
            return Err(invalid());
        }
        let url = Url::parse(&self.url).map_err(|_| invalid())?;
        let account = url
            .host_str()
            .and_then(|h| h.strip_suffix(".r2.cloudflarestorage.com"));
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
            || url.fragment().is_some()
            || !account.is_some_and(|a| {
                !a.is_empty()
                    && a.bytes().all(|b| {
                        b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'
                    })
            })
            || !url
                .query_pairs()
                .any(|(k, v)| k == "X-Amz-Signature" && !v.is_empty())
        {
            return Err(invalid());
        }
        Ok((url, idx))
    }
}
impl Attempt<'_> {
    async fn json<T: DeserializeOwned>(
        &self,
        key: &HeaderValue,
        method: Method,
        path: &str,
        body: Value,
    ) -> Result<T, Error> {
        let response = self
            .provider
            .request(method, path, key)?
            .json(&body)
            .send()
            .await
            .map_err(|_| invalid())?;
        http::decode(response, 2 << 20).await.map_err(|_| invalid())
    }
    pub(super) async fn publish(&self, key: &HeaderValue) -> Result<String, Error> {
        self.guard(None).await?;
        self.provider.account(key).await?;
        if let Some(t) = &self.site.target {
            let previous = self.provider.site(key, &t.slug).await?;
            if previous["currentVersionId"] != t.base_version_id
                || !previous["pendingVersionId"].is_null()
                || previous["access"]["mode"] != "anyone_with_link"
            {
                return Err(invalid());
            }
        }
        let mut bytes = Vec::with_capacity(self.site.files.len());
        let mut manifest = Vec::with_capacity(self.site.files.len());
        for f in &self.site.files {
            bytes.push(Some(
                crate::attachments::verified_bytes(f.selection.id, f.bytes, &f.sha256)
                    .await?,
            ));
            manifest.push(json!({"path":f.selection.path,"size":f.bytes,"contentType":f.media_type,"hash":f.sha256}));
        }
        let mut payload = json!({"files":manifest,"displayName":self.site.title});
        let (method, path) = if let Some(t) = &self.site.target {
            payload["baseVersionId"] = json!(t.base_version_id);
            (Method::PUT, format!("publish/{}", t.slug))
        } else {
            payload["ttlSeconds"] = Value::Null;
            (Method::POST, String::from("publish"))
        };
        self.guard(Some("creating version")).await?;
        let staged: Staged = self.json(key, method, &path, payload).await?;
        let slug = &staged.slug;
        let plan = &staged.upload;
        if !valid_slug(slug)
            || !version_id(&plan.version_id)
            || !staged.requires_finalize
            || !staged.publish_status.matches(&self.provider.account)
            || self
                .site
                .target
                .as_ref()
                .map_or(staged.is_live, |t| t.slug != *slug)
        {
            return Err(invalid());
        }
        self.receipt("uploading", slug, &plan.version_id).await?;
        let mut planned = HashSet::new();
        let mut uploads = Vec::new();
        for upload in &plan.uploads {
            if !planned.insert(upload.path.as_str()) {
                return Err(invalid());
            }
            uploads.push(upload.target(&self.site.files)?);
        }
        for skipped in &plan.skipped {
            if !planned.insert(skipped.as_str()) {
                return Err(invalid());
            }
        }
        if planned.len() != self.site.files.len()
            || self
                .site
                .files
                .iter()
                .any(|f| !planned.contains(f.selection.path.as_str()))
        {
            return Err(invalid());
        }
        for (url, i) in uploads {
            self.guard(None).await?;
            let response = http::client()?
                .put(url)
                .header(
                    reqwest::header::CONTENT_TYPE,
                    &self.site.files[i].media_type,
                )
                .body(bytes[i].take().ok_or_else(invalid)?)
                .send()
                .await
                .map_err(|_| invalid())?;
            if !response.status().is_success() {
                return Err(invalid());
            }
        }
        self.guard(Some("finalizing")).await?;
        let result: Final = self
            .json(
                key,
                Method::POST,
                &format!("publish/{slug}/finalize"),
                json!({"versionId":plan.version_id}),
            )
            .await?;
        if !result.success
            || result.slug != *slug
            || !version_id(&result.current_version_id)
            || !result.publish_status.matches(&self.provider.account)
            || result.publish_status.state != "live"
            || (!result.unchanged && result.current_version_id != plan.version_id)
            || (self.site.target.is_none()
                && (result.publish_status.persistence != "permanent"
                    || result.publish_status.expires_at.is_some()))
        {
            return Err(invalid());
        }
        self.receipt("checking access", slug, &result.current_version_id)
            .await?;
        if self.site.target.is_none() {
            self.guard(None).await?;
            self.json::<Value>(key,Method::PATCH,&format!("publish/{slug}/access"),json!({"mode":"anyone_with_link","allowedEmails":[],"allowedDomains":[],"notify":false})).await?;
        }
        self.guard(None).await?;
        let site = self.provider.site(key, slug).await?;
        result.verify(&self.site, &site)
    }
}

impl Final {
    fn verify(&self, approved: &Site<File>, site: &Value) -> Result<String, Error> {
        let observed = site["manifest"].as_array().ok_or_else(invalid)?;
        if site["currentVersionId"] != self.current_version_id
            || site["displayName"] != approved.title
            || site["access"]["mode"] != "anyone_with_link"
            || site["manifestTruncated"] != false
            || observed.len() != approved.files.len()
            || !approved.files.iter().all(|f| {
                observed.iter().any(|item| {
                    item["path"] == f.selection.path
                        && item["size"] == f.bytes
                        && item["contentType"]
                            .as_str()
                            .is_some_and(|v| normalized(v) == normalized(&f.media_type))
                        && item.get("hash").is_none_or(|h| h == &f.sha256)
                })
            })
        {
            return Err(invalid());
        }
        let evidence = if observed.iter().all(|item| item.get("hash").is_some()) {
            "All file hashes verified."
        } else {
            "File paths, sizes and types verified. here.now did not return every file hash."
        };
        let mut message =
            format!("Published. Anyone with the link can view these files. {evidence}");
        if let Some(date) = self.publish_status.expires_at {
            message.push_str(&format!(" Existing expiry: {}.", date.to_rfc3339()));
        }
        Ok(message)
    }
}
