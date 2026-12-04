use super::transport::{Host, observe};
use super::{
    config::{Deployment, Recipe},
    *,
};
use crate::ops::{
    registry::Definition,
    runtime::{Registry, claims::Claim},
};
use serde::Serialize;

pub(in crate::ops) fn register(
    registry: &mut Registry,
    has_repository: bool,
) -> Result<(), Error> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Job {
        key: String,
        label: String,
        description: &'static str,
        capability: &'static str,
        resource_class: &'static str,
        resource_keys: Vec<String>,
        timeout_ms: u32,
        attempt_limit: u8,
        retry_safe: bool,
        interval_seconds: Option<u32>,
    }
    let cfg = Deployment::load()?;
    let mut automatic_keys = vec!["homelab:deployment-policy".to_owned()];
    for target in &cfg.targets {
        if target.executor().is_some() {
            let (def, raw) = repair::definition(&cfg, target)?;
            registry.insert(def.key.clone(), (def, raw));
        }
        if !has_repository {
            continue;
        }
        let mut keys = Vec::new();
        for host in target.auth.as_deref().into_iter().chain([target]) {
            for key in cfg.resource_keys(host)? {
                if !automatic_keys.contains(&key) {
                    automatic_keys.push(key.clone());
                }
                if !keys.contains(&key) {
                    keys.push(key);
                }
            }
        }
        let raw = serde_json::to_string(&Job {
            key: format!("homelab.prepare.{}", target.id),
            label: format!("Prepare release: {}", target.label),
            description: "Check the published release and current deployment before confirmation.",
            capability: "updates:refresh",
            resource_class: "network",
            resource_keys: keys,
            timeout_ms: 60_000,
            attempt_limit: 1,
            retry_safe: true,
            interval_seconds: None,
        })?;
        let def: Definition = serde_json::from_str(&raw)?;
        registry.insert(def.key.clone(), (def, raw));
    }
    if has_repository && !cfg.targets.is_empty() {
        let raw = serde_json::to_string(&Job {
            key: "homelab.automatic".into(),
            label: "Check automatic Homelab deployment".into(),
            description: "Deploy qualified stable releases only under an enabled policy and within its maintenance window.",
            capability: "updates:configure",
            resource_class: "network",
            resource_keys: automatic_keys,
            timeout_ms: 300_000,
            attempt_limit: 1,
            retry_safe: false,
            interval_seconds: Some(300),
        })?;
        let def: Definition = serde_json::from_str(&raw)?;
        registry.insert(def.key.clone(), (def, raw));
    }
    Ok(())
}

fn invalid() -> Error {
    Error::precondition(
        "The release or host evidence changed. Prepare the release again.",
    )
}

/// The verified publication may contain other artifacts for installations with different roles.
pub(super) fn manifest(
    target: &Recipe,
    published: &Value,
) -> Result<Option<Value>, Error> {
    let mut images = published["images"].as_array().ok_or_else(invalid)?.clone();
    if published["verified"] != true {
        return Ok(None);
    }
    for (needed, key) in [
        (target.browser_config_file.is_some(), "browser"),
        (target.local_code_config_file.is_some(), "code"),
    ] {
        if needed {
            let Some(extra) = published[key]["images"].as_array() else {
                return Ok(None);
            };
            images.extend(extra.iter().cloned());
        }
    }
    if target
        .auth
        .as_deref()
        .into_iter()
        .chain([target])
        .flat_map(|t| &t.services)
        .any(|s| !images.iter().any(|i| i["app"] == s.app))
    {
        return Err(invalid());
    }
    // The separately installed 1.0.1 host accepts only the original deployment plan role.
    for image in &mut images {
        if image["app"] == "code-check" {
            image["app"] = json!(homelab_versions::LEGACY_CODE_CHECK_ROLE);
        }
    }
    let mut release = json!({"repository":published["repository"],"version":published["version"],"revision":published["revision"],"images":images});
    for key in ["authSchema", "dashboardSchema"] {
        if let Some(v) = published.get(key) {
            release[key] = v.clone();
        }
    }
    Ok(Some(release))
}

/// Identical immutable images may need repair. A different image at the same version
/// is ineligible, as are mixed or newer versions on a separate identity host.
pub(super) fn auth_current(
    auth: &Recipe,
    release: &Value,
    observed: &Value,
) -> Result<bool, Error> {
    if observed["targetHash"] != evidence::digest(&json!(auth)) {
        return Err(invalid());
    }
    let images = release["images"].as_array().ok_or_else(invalid)?;
    let mut exact = true;
    let mut healthy = true;
    let mut all_older = true;
    let version = parse_version(release["version"].as_str().ok_or_else(invalid)?)
        .ok_or_else(invalid)?;
    for s in &auth.services {
        let candidate = images
            .iter()
            .find(|v| v["app"] == s.app)
            .and_then(|v| v["reference"].as_str())
            .ok_or_else(invalid)?;
        let c = &observed["containers"][&s.name];
        let image = c["image"].as_str().ok_or_else(invalid)?;
        exact &= image == candidate;
        healthy &= c["running"] == true && c["health"] == "healthy";
        let installed = image_version(
            release["repository"].as_str().ok_or_else(invalid)?,
            &s.app,
            image,
        );
        all_older &= installed.is_some_and(|v| v < version);
    }
    if exact {
        Ok(healthy
            && auth
                .units
                .iter()
                .all(|u| observed["units"][u]["active"] == "active"))
    } else if all_older {
        Ok(false)
    } else {
        Err(invalid())
    }
}
pub(super) fn image_version(repo: &str, role: &str, image: &str) -> Option<[u64; 3]> {
    let package = homelab_versions::release_package(role);
    let tag = image
        .strip_prefix(&format!("ghcr.io/{}/{package}:", repo.to_ascii_lowercase()))?;
    let (version, digest) = tag.split_once("@sha256:")?;
    evidence::hash(&json!(digest), 64)
        .then(|| parse_version(version))
        .flatten()
}
pub(super) fn parse_version(s: &str) -> Option<[u64; 3]> {
    let parts = s
        .split('.')
        .map(|p| {
            if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            p.parse::<u64>()
                .ok()
                .filter(|v| *v <= 9_007_199_254_740_991)
        })
        .collect::<Option<Vec<_>>>()?;
    parts.try_into().ok()
}

pub(in crate::ops) async fn run(pool: &PgPool, claim: &Claim) -> Result<(), Error> {
    empty(&claim.payload)?;
    let cfg = Deployment::load()?;
    let target = cfg.target(
        claim
            .action
            .strip_prefix("homelab.prepare.")
            .ok_or_else(invalid)?,
    )?;
    let published = published::collect().await?;
    let configuration = target.revision(&cfg.connections)?;
    let prepared = if let Some(release) = manifest(target, &published)? {
        let observed = observe(&Host, &cfg, target, &release, false, false).await?;
        let mut plan =
            json!({"configuration":configuration,"release":release,"expected":observed});
        if let Some(auth) = target.auth.as_deref() {
            let auth_observed = observe(&Host, &cfg, auth, &release, true, false).await?;
            auth_current(auth, &release, &auth_observed)?;
            plan["authExpected"] = auth_observed;
        }
        if !evidence::plan(&plan) {
            return Err(invalid());
        }
        plan
    } else {
        json!({"configuration":configuration,"publication":{"state":inventory::missing_artifact_status(&published),"version":published["version"],"buildUrl":published["buildUrl"]}})
    };
    let mut tx = claim.queue_transaction(pool).await?;
    if prepared.get("release").is_some()
        && sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM release_deployments WHERE finished_at IS NULL)",
        )
        .fetch_one(&mut *tx)
        .await?
    {
        return Err(Error::conflict(
            "Deployment already started. Prepare again after it finishes.",
        ));
    }
    sqlx::query("INSERT INTO operation_snapshots(key,value,captured_at) VALUES($1,$2,now()) ON CONFLICT(key) DO UPDATE SET value=excluded.value,captured_at=excluded.captured_at")
        .bind(&claim.action).bind(prepared).execute(&mut *tx).await?;
    crate::events::append(
        &mut tx,
        "system:operations",
        "releases.prepared",
        &target.id,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}
