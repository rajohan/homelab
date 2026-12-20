use super::{
    config::{Driver, Target},
    regex, report,
};
use homelab_versions::targets::ha;
use serde_json::{Value, json};

pub(super) use homelab_versions::change;

/// Only a namespace provider on the same Docker host and in the same project
/// can replace this consumer as part of its own upgrade.
pub(super) fn recreates(provider: &Target, consumer: &Target) -> bool {
    matches!(
        (&provider.driver, &consumer.driver),
        (Driver::Docker { project, namespace_dependents: Some(services), .. },
         Driver::Docker { project: other, service, .. })
            if project == other && services.contains(service) && provider.same_endpoint(consumer)
    )
}

/// An ambiguous match must never select an installer by configuration order.
pub(super) fn owner<'a>(
    targets: &'a [Target],
    source: &str,
    item: &Value,
) -> Option<&'a Target> {
    let mut matches = targets
        .iter()
        .filter(|t| t.source == source && owns(t, item));
    matches.next().filter(|_| matches.next().is_none())
}

pub(super) fn owns(target: &Target, item: &Value) -> bool {
    let id = item["id"].as_str().unwrap_or("");
    match &target.driver {
        Driver::Apt => {
            item["kind"] == "os"
                && regex!(r"^apt:[a-z0-9][a-z0-9+.-]*(?::[a-z0-9]+)?$").is_match(id)
        }
        Driver::Docker { name, .. } => {
            item["kind"] == "container" && item["name"].as_str() == Some(name)
        }
        Driver::Native { item: software, .. } => {
            matches!(item["kind"].as_str(), Some("runtime" | "application"))
                && match software.strip_suffix('*') {
                    Some(prefix) => id.strip_prefix(prefix).is_some_and(|app| {
                        regex!(r"^[a-z][a-z0-9_]{0,63}$").is_match(app)
                    }),
                    None => id == software,
                }
        }
        Driver::HomeAssistant { item: s, .. } if s == "ha:addon:*" => {
            item["kind"] == "application" && ha::addon_slug(id).is_some()
        }
        Driver::HomeAssistant { item: s, .. } => {
            id == s
                && item["kind"]
                    == if target.restarts_vm() {
                        "os"
                    } else {
                        "application"
                    }
        }
    }
}
pub(super) fn control(target: &Target, report: &Value, item: &Value) -> Value {
    let kind = &item["kind"];
    let reason = if !owns(target, item) {
        Some("This software is not owned by the selected update target.")
    } else if report::stale(report) {
        Some("Refresh the software inventory before installing an update.")
    } else if item["held"] == true {
        Some("This package is held. Remove the hold on its host before updating.")
    } else if matches!(&target.driver,Driver::Native{release,..} if item["release"].as_str()!=Some(release))
    {
        Some("The reported release provider does not match the configured update target.")
    } else if matches!(&target.driver,Driver::Docker{tracking_tag,..} if !item["release"].is_null()||item["imageTag"].as_str()!=tracking_tag.as_deref())
    {
        Some("The reported image channel does not match the configured update target.")
    } else if item["rollout"].is_string() {
        Some(
            "Nextcloud's update server does not offer this release to this server yet. It becomes available when Nextcloud's rollout reaches this server.",
        )
    } else if item["release"] == "nextcloud"
        && item["status"] == "unknown"
        && item.get("offered").is_none()
    {
        Some(
            "The host could not confirm which release Nextcloud's update server offers this server. Refresh the software inventory to try again.",
        )
    } else if (kind != "os" || matches!(target.driver, Driver::HomeAssistant { .. }))
        && (report["checkedAt"].is_null() || item["candidateVerified"] != true)
    {
        Some("The worker must verify the available version before installation.")
    } else if item["status"] != "available"
        || item["available"].as_str().is_none_or(str::is_empty)
    {
        Some("No verified update is available.")
    } else if target.home_assistant_update() == Some(ha::Update::Checksummed)
        && item["availableChecksum"].is_null()
    {
        Some("Refresh Home Assistant to verify the published checksum.")
    } else if kind == "container"
        && !regex!(r"@sha256:[a-f0-9]{64}$")
            .is_match(item["availableImage"].as_str().unwrap_or(""))
    {
        Some("A pinned candidate image is required before updating.")
    } else {
        None
    };
    let target_revision = Value::String(target.revision());
    let mut revision = Vec::with_capacity(21);
    revision.extend([&target_revision, &report["capturedAt"]]);
    revision.extend(
        [
            "id",
            "name",
            "kind",
            "installed",
            "available",
            "status",
            "held",
            "security",
            "image",
            "availableImage",
            "installedVersion",
            "availableVersion",
            "release",
            "imageTag",
        ]
        .map(|s| &item[s]),
    );
    revision.extend(["os", "architecture", "variant"].map(|k| &item["platform"][k]));
    if !item["availableChecksum"].is_null() {
        revision.push(&item["availableChecksum"]);
    }
    let digest_only;
    if item["digestOnly"] == true {
        digest_only = Value::from("digest-only");
        revision.push(&digest_only);
    }
    let mut result = json!({"target":target.id,"revision":crate::ops::sha256(&serde_json::to_vec(&revision).unwrap()),"change":change(item),"allowed":reason.is_none(),"reason":reason});
    if target.latest() {
        result["latestOnly"] = true.into();
    }
    result
}
/// A dashboard deployment can precede the host upgrade. Only the worker's
/// direct APT observation can confirm support for replanning these packages.
pub(super) fn waiting_for_planner(report: &Value, item: &Value) -> bool {
    homelab_versions::samba_candidate(item)
        && report["aptPlanner"].as_u64().unwrap_or_default()
            < homelab_versions::SAMBA_PLANNER
}

pub(super) fn automatic_keys(t: &Target, item: &Value) -> (String, Vec<String>) {
    let target_revision = Value::String(t.revision());
    let mut components = vec![
        &target_revision,
        &item["id"],
        &item["available"],
        &item["availableImage"],
    ];
    if !item["availableChecksum"].is_null() {
        components.push(&item["availableChecksum"]);
    }
    let original = format!(
        "automatic-update:{}:{}",
        t.id,
        crate::ops::sha256(&serde_json::to_vec(&components).unwrap())
    );
    let rpi = matches!(t.driver, Driver::Apt)
        && regex!(
            r"^apt:linux-(?:(?:base|headers|image)-rpi-(?:2712|v8)|libc-dev):arm64$"
        )
        .is_match(item["id"].as_str().unwrap_or(""))
        && regex!(r"\+rpt[0-9]+$").is_match(item["available"].as_str().unwrap_or(""));
    if matches!(t.driver, Driver::Apt) {
        // Each planner change that admits more gets a new key, so an update the earlier
        // planner refused before dpkg gets one more attempt with the new one.
        let mut previous = vec![original.clone(), format!("{original}:apt-plan-v2")];
        if rpi {
            previous.push(format!("{original}:rpi-kernel-v1"));
        }
        let v3 = format!("{original}:apt-plan-v3");
        if homelab_versions::samba_candidate(item) {
            previous.push(v3);
            (
                format!("{original}:apt-plan-v{}", homelab_versions::SAMBA_PLANNER),
                previous,
            )
        } else {
            (v3, previous)
        }
    } else {
        (original, Vec::new())
    }
}
