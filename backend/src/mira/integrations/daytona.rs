use serde::{Deserialize, Serialize};
use uuid::Uuid;

mod cleanup;
mod control;
mod jobs;
mod program;
pub(crate) use jobs::cycle as reconcile;

pub(in crate::mira) fn heartbeat() -> Option<serde_json::Value> {
    let c = configuration().ok()??;
    control::Provider::new(c).ok()?;
    Some(
        serde_json::json!({"key":"daytona","owner":c.binding.owner,"bindingHash":c.binding.hash,"sendConfigured":c.qualified()}),
    )
}
impl Configured {
    fn qualified(&self) -> bool {
        self.target.project_id.is_some()
            && env_value("HOMELAB_MIRA_DAYTONA_QUALIFIED_BINDING_HASH").as_deref()
                == Some(self.binding.hash.as_str())
    }
}

use super::bindings::{Binding, env_value, identifier};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Target {
    trust_boundary: String,
    network_access: String,
    owner: String,
    organization_id: String,
    snapshot_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    project_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    platform_image: Option<Image>,
    target: String,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Image {
    source: String,
    bootstrap_sha256: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Policy {
    version: u8,
    cpu: u8,
    memory: u8,
    disk: u8,
    idle_minutes: u8,
    bun_version: &'static str,
    bun_revision: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    platform: Option<u8>,
    #[serde(flatten)]
    launcher: Option<Launcher>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Launcher {
    launcher_version: u8,
    platform_user: &'static str,
    cpu_architecture: &'static str,
    no_new_privileges: bool,
}

struct Configured {
    binding: Binding,
    target: Target,
}
fn configuration() -> Result<Option<&'static Configured>, &'static str> {
    static CONFIG: std::sync::OnceLock<Result<Option<Configured>, &'static str>> =
        std::sync::OnceLock::new();
    CONFIG
        .get_or_init(load)
        .as_ref()
        .map(Option::as_ref)
        .map_err(|e| *e)
}
pub(super) fn configured() -> Result<Option<Binding>, &'static str> {
    Ok(configuration()?.map(|c| c.binding.clone()))
}
pub(in crate::mira) fn daytona_record(
    owner: &str,
) -> Result<Option<(serde_json::Value, String)>, crate::Error> {
    configuration()
        .map_err(crate::Error::precondition)?
        .filter(|c| c.binding.owner == owner)
        .map(|c| Ok((serde_json::to_value(&c.target)?, c.binding.hash.clone())))
        .transpose()
}
/// Both dashboard and executor derive qualification from the same released program.
pub(crate) async fn qualify(preflight: bool) -> Result<String, crate::Error> {
    let config = configuration()
        .map_err(crate::Error::precondition)?
        .filter(|c| c.target.project_id.is_some())
        .ok_or_else(|| {
            crate::Error::precondition(
                "Configure a Daytona v2 project before qualifying it.",
            )
        })?;
    if preflight {
        control::Provider::new(config)?.preflight().await?;
    }
    Ok(config.binding.hash.clone())
}
fn load() -> Result<Option<Configured>, &'static str> {
    let read = |suffix: &str| env_value(&format!("HOMELAB_MIRA_DAYTONA_{suffix}"));
    let [
        owner,
        organization,
        project,
        image,
        snapshot,
        platform,
        region,
        trust,
        network,
    ] = [
        "OWNER",
        "ORGANIZATION_ID",
        "PROJECT_ID",
        "IMAGE_ID",
        "SNAPSHOT_ID",
        "PLATFORM_SOURCE",
        "TARGET",
        "TRUST_BOUNDARY",
        "NETWORK_ACCESS",
    ]
    .map(read);
    if [
        &owner,
        &organization,
        &project,
        &image,
        &snapshot,
        &platform,
        &region,
        &trust,
        &network,
    ]
    .iter()
    .all(|s| s.is_none())
    {
        return Ok(None);
    }
    let invalid = "Daytona requires an owner, immutable image, dedicated organization, region and network policy.";
    let owner = owner.filter(|s| crate::mail::valid_id(s)).ok_or(invalid)?;
    let organization = organization.filter(|s| identifier(s)).ok_or(invalid)?;
    let region = region
        .filter(|s| {
            (1..=63).contains(&s.len())
                && s.as_bytes()[0] != b'-'
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
        .ok_or(invalid)?;
    if trust.as_deref() != Some("dedicated-organization")
        || network.as_deref() != Some("provider-default")
        || project.is_some() != image.is_some()
        || platform.is_some() && image.is_none()
        || project.as_ref().is_some_and(|id| !identifier(id))
    {
        return Err(invalid);
    }
    let snapshot = image.or(snapshot).ok_or(invalid)?;
    if !identifier(&snapshot)
        || if project.is_some() {
            snapshot
                .strip_prefix("img_")
                .is_none_or(|id| !identifier(id))
        } else {
            Uuid::try_parse(&snapshot).is_err()
        }
    {
        return Err(invalid);
    }
    let program = if let Some(source) = platform.as_deref() {
        if !valid_source(source) {
            return Err("Invalid Daytona platform image digest.");
        }
        Some(program::load()?)
    } else {
        None
    };
    let target = Target {
        trust_boundary: "dedicated-organization".into(),
        network_access: "provider-default".into(),
        owner: owner.clone(),
        organization_id: organization,
        snapshot_id: snapshot,
        project_id: project,
        platform_image: platform.zip(program.as_ref()).map(|(source, bytes)| Image {
            source,
            bootstrap_sha256: crate::ops::sha256(bytes),
        }),
        target: region,
    };
    let hash = fingerprint(&target)?;
    let legacy = target.project_id.is_none();
    Ok(Some(Configured {
        target,
        binding: Binding {
            owner,
            hash,
            legacy,
        },
    }))
}

fn fingerprint(target: &Target) -> Result<String, &'static str> {
    let policy = Policy {
        version: if target.project_id.is_some() { 4 } else { 3 },
        cpu: 4,
        memory: 8,
        disk: 10,
        idle_minutes: 5,
        bun_version: include_str!("../../../../.bun-version").trim(),
        bun_revision: include_str!("../../../../.bun-revision").trim(),
        platform: target.project_id.as_ref().map(|_| 2),
        launcher: target.platform_image.as_ref().map(|_| Launcher {
            launcher_version: 2,
            platform_user: "nobody",
            cpu_architecture: "amd64",
            no_new_privileges: true,
        }),
    };
    crate::mira::turns::fingerprint(&(target, &policy))
        .map_err(|_| "Invalid Daytona execution policy.")
}

fn valid_source(source: &str) -> bool {
    source
        .strip_prefix("docker.io/daytonaio/")
        .and_then(|name| name.split_once("@sha256:"))
        .is_some_and(|(repo, digest)| {
            let lower = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
            (1..=127).contains(&repo.len())
                && lower(repo.as_bytes()[0])
                && repo
                    .bytes()
                    .all(|b| lower(b) || matches!(b, b'.' | b'_' | b'-'))
                && digest.len() == 64
                && digest
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        })
}

/// Verify the resource name from the original recorded ownership policy.
/// Retired profiles are evidence for an existing job and never authorize execution.
pub(in crate::mira) fn recorded_name(
    raw: &str,
    owner: &str,
    id: Uuid,
    recorded: &str,
) -> Result<String, crate::Error> {
    use indexmap::IndexMap;
    use std::sync::LazyLock;
    type HistoricalPolicy = IndexMap<String, serde_json::Value>;
    static RETIRED: LazyLock<Vec<HistoricalPolicy>> = LazyLock::new(|| {
        serde_json::from_str(include_str!("daytona_retired_policies.json"))
            .expect("archived policy data")
    });
    let invalid = || {
        crate::Error::precondition(
            "The original Daytona sandbox identity could not be verified.",
        )
    };
    let t: Target = serde_json::from_str(raw).map_err(|_| invalid())?;
    if t.owner != owner
        || t.network_access != "provider-default"
        || t.trust_boundary != "dedicated-organization"
        || !identifier(&t.organization_id)
        || !identifier(&t.snapshot_id)
        || t.project_id.as_ref().is_some_and(|p| !identifier(p))
        || !crate::mail::valid_id(owner)
        || !super::super::proposals::valid_hash(recorded)
        || !(1..=63).contains(&t.target.len())
        || t.target.starts_with('-')
        || !t
            .target
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        || t.platform_image.as_ref().is_some_and(|i| {
            !valid_source(&i.source)
                || !super::super::proposals::valid_hash(&i.bootstrap_sha256)
        })
    {
        return Err(invalid());
    }
    if fingerprint(&t).map_err(|_| invalid())? != recorded
        && !RETIRED.iter().any(|p| {
            super::super::turns::fingerprint(&(&t, p)).is_ok_and(|h| h == recorded)
        })
    {
        return Err(invalid());
    }
    Ok(format!("mira-{}-{id}", &recorded[..16]))
}
