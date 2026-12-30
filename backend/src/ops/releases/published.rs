use super::*;
use crate::ops::http::failed;
use homelab_versions::preview::Archives;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, future::Future};
use url::Url;

pub(in crate::ops) const DEFINITION: &str = r#"{"key":"homelab.release","label":"Check Homelab release","description":"Read published release images and their test status.","capability":"updates:refresh","intervalSeconds":600,"resourceClass":"network","resourceKeys":["snapshot:homelab.release"],"timeoutMs":30000,"attemptLimit":3,"retrySafe":true}"#;

// GitHub can return alpha.9 before alpha.12. Rank a full page by product
// version before limiting the picker to ten entries.
const RECENT: &str = "/releases?per_page=30";
pub(super) fn is_prerelease(version: &str) -> bool {
    product::parse(version).is_some_and(|v| v.build != product::STABLE)
}

/// Empty jobs always check the latest stable release. Reject a malformed manual
/// selection instead of interpreting it as permission to check another version.
pub(in crate::ops) fn selection(payload: &Value) -> Result<Option<&str>, Error> {
    if let Some(fields) = payload.as_object() {
        if fields.is_empty() {
            return Ok(None);
        }
        if fields.len() == 1
            && let Some(version) = fields.get("prerelease").and_then(Value::as_str)
            && is_prerelease(version)
        {
            return Ok(Some(version));
        }
    }
    Err(Error::bad("Choose a valid Homelab pre-release."))
}

trait Api {
    fn json(&self, path: &str) -> impl Future<Output = Result<Value, Error>> + Send;
    fn asset(
        &self,
        id: u64,
        limit: usize,
    ) -> impl Future<Output = Result<Vec<u8>, Error>> + Send;
}
struct GitHub {
    base: String,
}
impl Api for GitHub {
    async fn json(&self, path: &str) -> Result<Value, Error> {
        let response = http::github_request(
            &format!("{}{path}", self.base),
            "application/vnd.github+json",
        )
        .await?
        .send()
        .await
        .map_err(|_| failed())?;
        let limit = if path == RECENT { 2_000_000 } else { 262144 };
        http::decode(response, limit).await
    }
    async fn asset(&self, id: u64, limit: usize) -> Result<Vec<u8>, Error> {
        let base = Url::parse(&self.base).map_err(|_| failed())?;
        let mut response = http::github_request(
            &format!("{}/releases/assets/{id}", self.base),
            "application/octet-stream",
        )
        .await?
        .send()
        .await
        .map_err(|_| failed())?;
        for _ in 0..3 {
            if !response.status().is_redirection() {
                break;
            }
            let target = response
                .headers()
                .get("location")
                .and_then(|h| h.to_str().ok())
                .and_then(|s| base.join(s).ok())
                .ok_or_else(failed)?;
            if target.scheme() != "https"
                || target.port().is_some()
                || !target.username().is_empty()
                || target.password().is_some()
                || !matches!(
                    target.host_str(),
                    Some(
                        "release-assets.githubusercontent.com"
                            | "objects.githubusercontent.com"
                    )
                )
            {
                return Err(failed());
            }
            drop(response);
            response = http::client()?
                .get(target)
                .header("Accept", "application/json")
                .send()
                .await
                .map_err(|_| failed())?;
        }
        http::body(response, limit).await
    }
}
#[derive(Deserialize)]
struct Asset {
    id: u64,
    name: String,
    state: Option<String>,
    size: Option<u64>,
    digest: Option<String>,
}
#[derive(Deserialize)]
struct Publication {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Run {
    id: u64,
    head_sha: String,
    event: String,
    path: String,
    status: String,
    conclusion: Option<String>,
    run_attempt: u64,
}
#[derive(Deserialize)]
struct RunList {
    workflow_runs: Vec<Run>,
}
#[derive(Deserialize)]
struct Record {
    name: String,
    expired: bool,
    digest: Option<String>,
    workflow_run: RunRef,
}
#[derive(Deserialize)]
struct RunRef {
    id: u64,
    head_sha: String,
}
#[derive(Deserialize)]
struct Artifacts {
    artifacts: Vec<Record>,
}
#[derive(Deserialize, Serialize)]
struct Image {
    app: String,
    reference: String,
}
fn image_matches(repo: &str, role: &str, image: &str, version: &str) -> bool {
    release_image_version(repo, role, image) == Some(version)
}
#[derive(Deserialize, Serialize)]
struct Manifest {
    #[serde(rename = "dashboardSchema", skip_serializing_if = "Option::is_none")]
    dashboard_schema: Option<String>,
    #[serde(rename = "authSchema", skip_serializing_if = "Option::is_none")]
    auth_schema: Option<String>,
    version: String,
    revision: String,
    platform: String,
    images: Vec<Image>,
}
fn one<'a>(assets: &'a [Asset], name: &str) -> Option<&'a Asset> {
    let mut candidates = assets.iter().filter(|a| a.name == name);
    let first = candidates.next()?;
    candidates.next().is_none().then_some(first)
}
struct Candidate<'a, A> {
    api: &'a A,
    publication: &'a Publication,
    repo: &'a str,
    version: &'a str,
    commit: &'a str,
    build: &'a Run,
}
impl<A: Api> Candidate<'_, A> {
    async fn verified(&self, kind: &str, bytes: &[u8]) -> Result<bool, Error> {
        let name = format!("{kind}-manifest-{}.json", self.build.run_attempt);
        let list: Artifacts = serde_json::from_value(
            self.api
                .json(&format!(
                    "/actions/runs/{}/artifacts?per_page=100&name={name}",
                    self.build.id
                ))
                .await?,
        )?;
        if list.artifacts.len() > 100 {
            return Err(failed());
        }
        let expected = format!("sha256:{}", sha256(bytes));
        Ok(list
            .artifacts
            .iter()
            .filter(|a| {
                a.name == name
                    && !a.expired
                    && a.digest.as_ref() == Some(&expected)
                    && a.workflow_run.id == self.build.id
                    && a.workflow_run.head_sha == self.commit
            })
            .count()
            == 1)
    }
    async fn runtime(&self, kind: &str, roles: &[&str]) -> Result<Value, Error> {
        let a = one(&self.publication.assets, &format!("{kind}-image.json"))
            .ok_or_else(failed)?;
        let bytes = self.api.asset(a.id, 16_384).await?;
        let m: Manifest = serde_json::from_slice(&bytes)?;
        if m.platform != "linux/amd64"
            || m.version != self.version
            || m.revision != self.commit
            || m.images.len() != roles.len()
            || !roles.iter().all(|role| {
                m.images.iter().any(|im| {
                    im.app == *role
                        && image_matches(self.repo, role, &im.reference, self.version)
                })
            })
            || !self.verified(kind, &bytes).await?
        {
            return Err(failed());
        }
        Ok(
            json!({"platform":m.platform,"version":m.version,"revision":m.revision,"images":m.images}),
        )
    }
    /// The workflow uploads the two release checksums as one uncompressed artifact.
    /// Neither a replacement GitHub asset nor an earlier build attempt can supply it.
    async fn archives(&self) -> Result<Archives, Error> {
        let digest = |arch: &str| {
            let name = format!("homelab-host-{}-linux-{arch}.tar.gz", self.version);
            one(&self.publication.assets, &name)
                .filter(|a| {
                    a.state.as_deref() == Some("uploaded")
                        && a.size.is_some_and(|n| (1..=512 << 20).contains(&n))
                })
                .and_then(|a| a.digest.as_deref()?.strip_prefix("sha256:"))
                .map(str::to_owned)
                .ok_or_else(failed)
        };
        let archives = Archives {
            version: self.version.into(),
            amd64: digest("amd64")?,
            arm64: digest("arm64")?,
        };
        if self.repo != "rajohan/homelab"
            || !archives.matches(self.version)
            || !self
                .verified("host", &serde_json::to_vec(&archives)?)
                .await?
        {
            return Err(failed());
        }
        Ok(archives)
    }
    async fn computer(&self) -> Result<Value, Error> {
        let version = self.version;
        let stem = format!("mira-computer-{version}-windows-x64");
        let a =
            one(&self.publication.assets, &format!("{stem}.json")).ok_or_else(failed)?;
        let installer = one(&self.publication.assets, &format!("{stem}-setup.exe"))
            .ok_or_else(failed)?;
        let bytes = self.api.asset(a.id, 1024 * 1024).await?;
        let m: Value = serde_json::from_slice(&bytes)?;
        let file = &m["installer"];
        if m["schemaVersion"] != 1
            || m["platform"] != "windows-x64"
            || m["version"] != version
            || m["revision"] != self.commit
            || file["name"] != installer.name
            || installer.state.as_deref() != Some("uploaded")
            || !installer.size.is_some_and(|s| {
                (1..=512 * 1024 * 1024).contains(&s) && Some(s) == file["size"].as_u64()
            })
            || !evidence::hash(&file["sha256"], 64)
            || installer.digest != file["sha256"].as_str().map(|s| format!("sha256:{s}"))
            || !self.verified("computer", &bytes).await?
        {
            return Err(failed());
        }
        Ok(
            json!({"version":version,"revision":self.commit,"size":file["size"],"sha256":file["sha256"],"url":format!("https://github.com/{}/releases/download/v{version}/{}",self.repo,installer.name)}),
        )
    }
}
enum Purpose {
    Inventory,
    Deployment,
    Windows,
}

async fn read(
    api: &impl Api,
    repo: &str,
    prerelease: Option<&str>,
    purpose: Purpose,
) -> Result<Value, Error> {
    let path = match prerelease {
        None => "/releases/latest".to_owned(),
        Some(v) if is_prerelease(v) => format!("/releases/tags/v{v}"),
        Some(_) => return Err(failed()),
    };
    let publication: Publication = serde_json::from_value(api.json(&path).await?)?;
    let tag = &publication.tag_name;
    let version = tag
        .strip_prefix('v')
        .filter(|v| match prerelease {
            Some(requested) => *v == requested,
            None => product::parse(v).is_some_and(|p| p.build == product::STABLE),
        })
        .ok_or_else(failed)?;
    if publication.draft
        || publication.prerelease != prerelease.is_some()
        || publication.assets.len() > 100
        || publication.assets.iter().any(|a| a.id == 0)
    {
        return Err(failed());
    }
    let mut reference = api.json(&format!("/git/ref/tags/{tag}")).await?["object"].take();
    if reference["type"] == "tag" && evidence::hash(&reference["sha"], 40) {
        reference = api
            .json(&format!(
                "/git/tags/{}",
                reference["sha"].as_str().ok_or_else(failed)?
            ))
            .await?["object"]
            .take();
    }
    if reference["type"] != "commit" || !evidence::hash(&reference["sha"], 40) {
        return Err(failed());
    }
    let commit = reference["sha"].as_str().ok_or_else(failed)?;
    let runs: RunList = serde_json::from_value(
        api.json(&format!(
            "/actions/runs?head_sha={commit}&event=release&per_page=100"
        ))
        .await?,
    )?;
    if runs.workflow_runs.len() > 100
        || runs
            .workflow_runs
            .iter()
            .any(|r| r.id == 0 || r.run_attempt == 0)
    {
        return Err(failed());
    }
    let build = runs
        .workflow_runs
        .iter()
        .filter(|r| {
            r.head_sha == commit
                && r.event == "release"
                && r.path == ".github/workflows/container-images.yml"
        })
        .max_by_key(|r| r.id);
    let mut result = json!({"browser":null,"code":null,"computer":null,"images":[],"repository":repo,"version":version,"revision":commit,"verified":false,
        "tests":build.map_or("not_started",|r|if r.status=="completed"{match r.conclusion.as_deref(){Some("success")=>"incomplete",Some(s)=>s,None=>"unknown"}}else{&r.status}),
        "url":format!("https://github.com/{repo}/releases/tag/{tag}"),"buildUrl":build.map(|r|format!("https://github.com/{repo}/actions/runs/{}",r.id))});
    if !publication
        .assets
        .iter()
        .any(|a| a.name == "container-images.json")
    {
        return Ok(result);
    }
    let asset = one(&publication.assets, "container-images.json").ok_or_else(failed)?;
    let bytes = api.asset(asset.id, 16_384).await?;
    let m: Manifest = serde_json::from_slice(&bytes)?;
    let roles = m
        .images
        .iter()
        .map(|i| i.app.as_str())
        .collect::<HashSet<_>>();
    if m.version != version
        || m.revision != commit
        || m.platform != "linux/amd64"
        || !(2..=3).contains(&m.images.len())
        || roles.len() != m.images.len()
        || !roles.contains("auth")
        || !roles.contains("dashboard")
        || m.images.iter().any(|i| {
            !matches!(i.app.as_str(), "dashboard" | "auth" | "mira")
                || !image_matches(repo, &i.app, &i.reference, version)
        })
    {
        return Err(failed());
    }
    for (key, value) in [
        ("authSchema", m.auth_schema),
        ("dashboardSchema", m.dashboard_schema),
    ] {
        if let Some(hash) = value {
            let value = json!(hash);
            if !evidence::hash(&value, 64) {
                return Err(failed());
            }
            result[key] = value;
        }
    }
    result["images"] = json!(m.images);
    result["tests"] =
        json!(build.map_or("unknown", |b| b.conclusion.as_deref().unwrap_or(&b.status)));
    if let Some(build) = build
        .filter(|b| b.status == "completed" && b.conclusion.as_deref() == Some("success"))
    {
        let candidate = Candidate {
            api,
            publication: &publication,
            repo,
            version,
            commit,
            build,
        };
        if candidate.verified("release", &bytes).await? {
            result["verified"] = json!(true);
            if matches!(purpose, Purpose::Windows) {
                result["computer"] = candidate.computer().await.unwrap_or(Value::Null);
                return Ok(result);
            }
            let (browser, code, computer) = tokio::join!(
                candidate.runtime("browser", &["mira-browser", "mira-browser-proxy"]),
                candidate.runtime("code-check", &["code-check"]),
                candidate.computer()
            );
            result["browser"] = browser.unwrap_or(Value::Null);
            result["code"] = code.unwrap_or(Value::Null);
            result["computer"] = computer.unwrap_or(Value::Null);
            // Keep deployment-only evidence out of the public release response.
            if matches!(purpose, Purpose::Deployment) && prerelease.is_some() {
                result["hostArchives"] = json!(candidate.archives().await.ok());
            }
        }
    }
    Ok(result)
}
fn source() -> Result<(GitHub, String), Error> {
    let repo = inventory::repository()?.ok_or_else(failed)?;
    Ok((
        GitHub {
            base: format!("https://api.github.com/repos/{repo}"),
        },
        repo,
    ))
}

pub(in crate::ops) async fn collect(prerelease: Option<&str>) -> Result<Value, Error> {
    let (api, repo) = source()?;
    read(&api, &repo, prerelease, Purpose::Inventory).await
}

pub(super) async fn deployment(prerelease: Option<&str>) -> Result<Value, Error> {
    let (api, repo) = source()?;
    read(&api, &repo, prerelease, Purpose::Deployment).await
}

/// Discovery supplies names only. Selecting one always verifies the exact tag.
fn previews<'a>(list: &'a Value, stable: &str) -> Option<Vec<&'a str>> {
    let stable = product::parse(stable)?;
    let mut versions = list
        .as_array()?
        .iter()
        .filter_map(|item| {
            let version = item["tag_name"].as_str()?.strip_prefix('v')?;
            let parsed = product::parse(version)?;
            (item["draft"] == false
                && item["prerelease"] == true
                && parsed.build != product::STABLE
                && parsed > stable)
                .then_some((parsed, version))
        })
        .collect::<Vec<_>>();
    versions.sort_unstable_by(|a, b| b.cmp(a));
    versions.dedup();
    Some(versions.into_iter().take(10).map(|(_, v)| v).collect())
}

pub(in crate::ops) async fn overview() -> Result<Value, Error> {
    let (api, repo) = source()?;
    // Reserve time for persistence within the 30-second job. Optional Windows
    // evidence must never invalidate the stable release or select a deployment.
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(23);
    let (release, recent) = tokio::join!(
        read(&api, &repo, None, Purpose::Inventory),
        tokio::time::timeout(std::time::Duration::from_secs(5), api.json(RECENT))
    );
    let mut release = release?;
    if let Ok(Ok(list)) = recent
        && let Some(versions) =
            previews(&list, release["version"].as_str().ok_or_else(failed)?)
    {
        release["prereleases"] = json!(versions);
        if let Some(&version) = versions.first()
            && tokio::time::Instant::now() < deadline
            && let Ok(Ok(mut preview)) = tokio::time::timeout_at(
                deadline,
                read(&api, &repo, Some(version), Purpose::Windows),
            )
            .await
        {
            // Share the stable sample's freshness without replacing the operator's
            // manually selected pre-release or exposing another deployment target.
            release["computerPrerelease"] = json!({
                "version": version,
                "revision": preview["revision"],
                "verified": preview["verified"],
                "tests": preview["tests"],
                "computer": preview["computer"].take(),
            });
        }
    }
    Ok(release)
}
