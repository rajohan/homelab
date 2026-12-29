//! Shared package versions and release identities for dashboard and host verification.
pub mod editor;
pub mod editor_sync;
pub mod exporter;
pub mod github;
pub mod preview;
pub mod product;
pub mod targets;

use chrono::NaiveDate;
use serde_json::Value;
use std::cmp::Ordering;
macro_rules! regex {
    ($literal:literal) => {{
        static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
        RE.get_or_init(|| regex::Regex::new($literal).expect("static expression"))
    }};
}
fn number(s: &str) -> &str {
    let n = s.trim_start_matches('0');
    if n.is_empty() { "0" } else { n }
}
fn compare(a: &str, b: &str) -> Ordering {
    let (a, b) = (number(a), number(b));
    a.len().cmp(&b.len()).then(a.cmp(b))
}
fn numeric(before: &[&str], after: &[&str]) -> Option<&'static str> {
    for n in 0..before.len().max(after.len()) {
        match compare(before.get(n).unwrap_or(&"0"), after.get(n).unwrap_or(&"0")) {
            Ordering::Less => {
                return Some(match n {
                    0 => "major",
                    1 => "minor",
                    _ => "patch",
                });
            }
            Ordering::Greater => return Some("unknown"),
            _ => {}
        }
    }
    None
}
fn epoch(s: &str) -> (&str, &str) {
    s.split_once(':')
        .filter(|(p, _)| !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit()))
        .unwrap_or(("0", s))
}
fn stable(s: &str, apt: bool) -> Option<Vec<&str>> {
    let mut s = if apt { epoch(s).1 } else { s };
    if apt
        && let Some((base, rev)) = s.rsplit_once('-')
        && rev.starts_with(|c: char| c.is_ascii_digit())
    {
        s = base;
    }
    let caps = regex!(r"^v?([0-9]+)\.([0-9]+)(?:\.([0-9]+))?(?:\+[a-zA-Z0-9.]+)?$")
        .captures(s)?;
    let parts = vec![
        caps.get(1)?.as_str(),
        caps.get(2)?.as_str(),
        caps.get(3).map_or("0", |v| v.as_str()),
    ];
    parts
        .iter()
        .all(|v| compare(v, "9007199254740991") != Ordering::Greater)
        .then_some(parts)
}
fn image(reference: &str) -> &str {
    let base = reference.split('@').next().unwrap_or("");
    let s = base.rsplit(':').next().unwrap_or("");
    regex!(r"-(?:alpine|bookworm|bullseye|trixie|slim)[0-9.-]*$")
        .find(s)
        .map_or(s, |m| &s[..m.start()])
}
fn calendar(s: &str) -> Option<(NaiveDate, &str, &str)> {
    let c=regex!(r"^(?:[0-9]+:)?((?:19|20)[0-9]{2})([0-9]{2})([0-9]{2})(-|ubuntu[0-9]+\.[0-9]{2}\.[0-9]{2}\.)([0-9]+)$").captures(s)?;
    let d = NaiveDate::from_ymd_opt(
        c[1].parse().ok()?,
        c[2].parse().ok()?,
        c[3].parse().ok()?,
    )?;
    Some((d, c.get(4)?.as_str(), c.get(5)?.as_str()))
}
/// Split a Debian version before the number that ends its Debian revision, so two
/// versions that differ only in that number compare as a packaging revision. The upstream
/// part may be any stable Debian upstream version, such as `2.11.0+samba4.22.11+dfsg`:
/// what matters is that it is the same in both. A prerelease, which Debian marks with `~`
/// (`2.0~rc1`) and some upstreams name outright (`2.0rc1`, `2.0-beta1`), stays under
/// review even when only its packaging changes.
fn revision(s: &str) -> Option<(&str, &str)> {
    let (base, rev) = s.rsplit_once('-')?;
    if !regex!(r"^(?:[0-9]+:)?[0-9][A-Za-z0-9.+-]*$").is_match(base)
        || regex!(
            r"(?i)(?:^|[0-9.+:-])(?:alpha|beta|rc|pre|preview|dev)[0-9]*(?:$|[.+-])"
        )
        .is_match(base)
        || !rev.starts_with(|c: char| c.is_ascii_digit())
        || !regex!(r"^(?:[A-Za-z0-9.+]|~bpo)+$").is_match(rev)
    {
        return None;
    }
    let tail = s.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    (tail < s.len()).then_some(s.split_at(tail))
}
fn dotted(s: &str) -> Option<Vec<&str>> {
    let s = epoch(s).1;
    let base = if let Some((base, rev)) = s.split_once('-') {
        if !rev.starts_with(|c: char| c.is_ascii_digit())
            || !regex!(r"^(?:[A-Za-z0-9.+]|~bpo)+$").is_match(rev)
        {
            return None;
        }
        base
    } else {
        s
    };
    regex!(r"^[0-9]+(?:\.[0-9]+)+$")
        .is_match(base)
        .then(|| base.split('.').collect())
}
/// A native Ubuntu package version such as `3.2.1ubuntu0.1`: a dotted numeric upstream
/// version and Ubuntu's own revision of it, with no Debian revision.
fn native(s: &str) -> Option<(&str, Vec<&str>)> {
    let c = regex!(r"^(?:[0-9]+:)?([0-9]+(?:\.[0-9]+)+)ubuntu([0-9]+(?:\.[0-9]+)*)$")
        .captures(s)?;
    Some((c.get(1)?.as_str(), c.get(2)?.as_str().split('.').collect()))
}
fn packaging(before: &str, after: &str) -> &'static str {
    match (calendar(before), calendar(after)) {
        // A date names when a release was made, not how large it is, so a later one is a
        // patch like any other packaging change, also across a new year.
        (Some((a, series, old)), Some((b, next, new))) if series == next => {
            return match b.cmp(&a) {
                Ordering::Greater => "patch",
                Ordering::Equal if compare(old, new) == Ordering::Less => "patch",
                _ => "unknown",
            };
        }
        (None, None) => {}
        _ => return "unknown",
    }
    match (native(before), native(after)) {
        (Some((a, old)), Some((b, new))) => {
            return match numeric(
                &a.split('.').collect::<Vec<_>>(),
                &b.split('.').collect::<Vec<_>>(),
            ) {
                Some(change) => change,
                // The same upstream release with a higher Ubuntu revision is a packaging
                // revision, like a higher Debian revision.
                None if a == b && numeric(&old, &new).is_some_and(|c| c != "unknown") => {
                    "patch"
                }
                None => "unknown",
            };
        }
        (None, None) => {}
        _ => return "unknown",
    }
    if let (Some((a, old)), Some((b, new))) = (revision(before), revision(after)) {
        if a == b && compare(old, new) == Ordering::Less {
            return "patch";
        }
        // A distribution's own update of a package adds a number to its revision:
        // `1ubuntu1` becomes `1ubuntu1.1`. The package it revises is the same.
        if after
            .strip_prefix(before)
            .is_some_and(|more| regex!(r"^(?:\.[0-9]+)+$").is_match(more))
        {
            return "patch";
        }
    }
    dotted(before)
        .zip(dotted(after))
        .and_then(|(a, b)| numeric(&a, &b))
        .unwrap_or("unknown")
}
/// The first APT planner that can compare Debian's Samba library versions.
pub const SAMBA_PLANNER: u64 = 4;

/// Scope the planner transition by candidate, never by the installed version.
/// A partial upgrade must not give the same candidate a different attempt key.
pub fn samba_candidate(item: &Value) -> bool {
    if item["kind"] != "os" {
        return false;
    }
    let id = item["id"].as_str().unwrap_or("");
    let version = item["available"].as_str().unwrap_or("");
    let embedded =
        regex!(r"^apt:(?:libtalloc2|libldb2|libtdb1|libtevent0t64)(?::[a-z0-9]+)?$")
            .is_match(id);
    (embedded || regex!(r"^apt:(?:samba|samba-common|samba-common-bin|samba-libs|smbclient|libsmbclient0|libwbclient0)(?::[a-z0-9]+)?$").is_match(id))
        && embedded == version.contains("+samba")
        && regex!(r"^(?:[0-9]+:)?[0-9]+\.[0-9]+\.[0-9]+(?:\+samba[0-9]+\.[0-9]+\.[0-9]+)?\+dfsg-[0-9]+\+deb[0-9]+u[0-9]+$").is_match(version)
}

/// A Debian security revision can also advance the bundled library. Compare its
/// own version only within the exact same Samba release and distribution.
fn samba_library(before: &str, after: &str) -> Option<&'static str> {
    let (old, a) = revision(epoch(before).1)?;
    let (new, b) = revision(epoch(after).1)?;
    let (left, release) = old.split_once("+samba")?;
    let (right, candidate) = new.split_once("+samba")?;
    if release != candidate
        || compare(a, b) != Ordering::Less
        || !regex!(r"^[0-9]+\.[0-9]+\.[0-9]+$").is_match(left)
    {
        return None;
    }
    numeric(&stable(left, false)?, &stable(right, false)?)
}

pub fn change(item: &Value) -> &'static str {
    let apt = item["kind"] == "os";
    let val = |k: &str| item[k].as_str().unwrap_or("");
    let (before, after) = (val("installed"), val("available"));
    if apt && compare(epoch(before).0, epoch(after).0) != Ordering::Equal {
        return "unknown";
    }
    if apt && regex!(r"^apt:tzdata(?::[a-z0-9]+)?$").is_match(val("id")) {
        let re = regex!(r"^(?:([0-9]+):)?([0-9]{4})(z*[a-z])(?:-[0-9][A-Za-z0-9.+]*)?$");
        if let (Some(a), Some(b)) = (re.captures(before), re.captures(after))
            && a.get(1).map(|m| m.as_str()) == b.get(1).map(|m| m.as_str())
            && (&a[2], &a[3]) < (&b[2], &b[3])
        {
            return "patch";
        }
        return "unknown";
    }
    if item["kind"] == "container"
        && item["digestOnly"] == true
        && item["candidateVerified"] == true
    {
        return "digest";
    }
    let is_container = item["kind"] == "container";
    let (old, new) = if is_container {
        (
            item["installedVersion"]
                .as_str()
                .unwrap_or_else(|| image(val("image"))),
            item["availableVersion"]
                .as_str()
                .unwrap_or_else(|| image(val("availableImage"))),
        )
    } else {
        (before, after)
    };
    let ls = regex!(r"-ls([0-9]+)$");
    let trim = |s| ls.find(s).map_or(s, |m| &s[..m.start()]);
    let (a, b) = if is_container {
        (trim(old), trim(new))
    } else {
        (old, new)
    };
    if let Some((left, right)) = stable(a, apt).zip(stable(b, apt)) {
        if let Some(change) = numeric(&left, &right) {
            return change;
        }
        if is_container {
            match (ls.captures(old), ls.captures(new)) {
                (Some(a), Some(b)) if compare(&a[1], &b[1]) != Ordering::Greater => {}
                (None, None) => {}
                _ => return "unknown",
            }
        }
        return "patch";
    }
    if apt && item["status"] == "available" && !after.is_empty() {
        if samba_candidate(item)
            && let Some(change) = samba_library(before, after)
        {
            return change;
        }
        packaging(before, after)
    } else {
        "unknown"
    }
}

/// Recorded in the operations journal when APT requires explicit review before installation.
pub const APT_REVIEW: &str = "The APT plan includes a dependency that needs manual approval. Review the package changes before starting this update manually.";

/// Recorded in the operations journal when Nextcloud's update server did not offer the
/// approved version to the host before anything was changed. Such an automatic attempt
/// leaves the version eligible again once the server offers it.
pub const NEXTCLOUD_NOT_OFFERED: &str = "Nextcloud's update server does not offer this version to this server yet. Nothing was changed. The update becomes available again when Nextcloud's rollout reaches this server.";

/// How many seconds the dashboard waits for the setup on Edge, and for a change of the
/// connection to CrowdSec's Central API. Edge counts the dashboard as present for the
/// same time while such a step runs, and no longer.
pub const SECURITY_SETUP_WAIT: u64 = 480;
pub const SECURITY_CONNECTION_WAIT: u64 = 300;

/// Operator-facing recovery guidance for error codes in host update receipts.
/// Command output and unrecognized errors stay on the host.
pub fn update_failure(operation: &str, code: &str) -> Option<&'static str> {
    Some(match (operation, code) {
        (
            "ha-install",
            "ha_card_unverified"
            | "ha_card_manifest_changed"
            | "ha_card_candidate_changed",
        ) => {
            "The dashboard card release or its installed checksum could not be verified. Refresh Home Assistant before retrying."
        }
        ("ha-install", "ha_program_candidate_changed") => {
            "The program or its approved release changed. Refresh Home Assistant and check the host tool version before retrying."
        }
        ("ha-install", "ha_program_unverified") => {
            "The guest replaced the program but its checksum did not match. Check the installed file before retrying."
        }
        ("ha-install", "ha_app_candidate_changed" | "ha_app_missing") => {
            "The Home Assistant app or its files changed since the last check. Refresh Home Assistant and review the available version."
        }
        ("ha-install", "ha_app_store_unverified") => {
            "Home Assistant did not confirm the new Alloy files in the app store. No update or rebuild was started. Refresh Home Assistant and check the offered version before retrying."
        }
        ("ha-install", "ha_app_unverified") => {
            "Home Assistant has the app's new files, but the rebuilt app could not be verified. Check the app's log in Home Assistant before retrying."
        }
        ("ha-install", "ha_candidate_changed") => {
            "The Home Assistant guest, component or candidate changed. Refresh the source and review the available version."
        }
        ("ha-install", "ha_update_rejected") => {
            "Supervisor rejected the update. Refresh Home Assistant and inspect its job history before trying again."
        }
        ("ha-install", "ha_update_unverified") => {
            "The Home Assistant update was sent once. Its installed version and health could not be verified. Check the guest before retrying."
        }
        ("native-install", "service-in-use") => {
            "Node Exporter has an active client. The automatic update stopped before replacing the program. Retry when idle."
        }
        ("native-install", "usage-unknown") => {
            "The host could not verify the same idle Node Exporter instance. Check the service and its listener before retrying."
        }
        ("native-install", "release_rate_limited") => {
            "GitHub temporarily limited release requests. Retry after the limit resets or configure authenticated release access."
        }
        ("native-install", "native_binary_too_large") => {
            "The application executable exceeds the updater's size limit. Check the installed updater before trying again."
        }
        ("native-install", "host_files_not_applied") => {
            "The host tool was updated. Writing this host's scripts and units did not finish. The host retries every 15 minutes; if it keeps failing, check homelab-host-files.service on the host."
        }
        ("native-install", "nextcloud_app_not_offered") => {
            "Nextcloud's app store no longer offers this release of the app. Refresh the software inventory to see the release it offers now."
        }
        ("native-install", "invalid_nextcloud_apps") => {
            "Nextcloud did not list its apps as expected. Run occ app:list on the host to see why before retrying."
        }
        ("native-install", "bootloader_not_staged" | "invalid_bootloader_status") => {
            "The bootloader update could not be staged or its status could not be read. Run rpi-eeprom-update on the host to see why before retrying."
        }
        ("native-install", "python_lock_changed") => {
            "The host tool on this host carries another PVE exporter lock than the one offered. Update the host tool, refresh the inventory and try again."
        }
        ("native-install", "invalid_python_environment" | "invalid_python_lock") => {
            "The PVE exporter's Python environment or its lock could not be read. Check the virtual environment on the host before retrying."
        }
        ("native-install", "release_client_unavailable") => {
            "The host could not initialize secure downloads. Check the system CA certificates and retry."
        }
        ("native-install", "native_install_changed") => {
            "The program version or service state changed during preparation. Refresh the software report before retrying."
        }
        ("native-install", "dns_policy_unavailable") => {
            "The host needs one valid AdGuard restart policy with both DNS checks. Check the host configuration before retrying."
        }
        ("native-install", "dns_activation_changed") => {
            "The host could not confirm the same local AdGuard instance and DNS checks. The update stopped before replacement. Check for a restart or a policy change."
        }
        ("native-install", "dns_peer_unavailable") => {
            "Cannot verify the other DNS server. Check the local AdGuard restart policy and the peer before retrying."
        }
        ("native-install", "dns_health_failed") => {
            "AdGuard was updated but the local DNS check failed. Keep the peer online and verify this resolver before continuing."
        }
        ("native-install", "release_download_failed") => {
            "The official release could not be downloaded. Refresh the source before retrying."
        }
        ("native-install", "invalid_nextcloud_upgrade") => NEXTCLOUD_NOT_OFFERED,
        ("native-install", "invalid_nextcloud_feed") => {
            "Nextcloud's update server answered without a release its updater can verify: an updater release, the official archive or its signature was missing. Nothing was changed."
        }
        ("native-install", "nextcloud_lock_unavailable") => {
            "Could not confirm exclusive access to Nextcloud. Check its directory, backup state and any active update before retrying."
        }
        ("native-install", "nextcloud_backup_paused") => {
            "A Nextcloud backup pause is recorded. Confirm that the backup has finished and Nextcloud has resumed before retrying."
        }
        ("native-install", "nextcloud_requires_recovery") => {
            "Nextcloud reports maintenance mode, a pending database upgrade or unfinished updater state. Recover it on its host and refresh its software report before retrying."
        }
        ("native-install", "nextcloud_integrity_changed") => {
            "Nextcloud's core files differ from its signed release. Nothing was changed. Restore the core files before updating."
        }
        ("native-install", "nextcloud_exact_update_unavailable") => {
            "The installed Nextcloud updater lacks the options to install one exact signed release. Nothing was changed. Update Nextcloud by hand."
        }
        ("native-install", "nextcloud_version_changed") => {
            "Nextcloud's installed version or PHP version changed, or the update would skip a major version. Nothing was changed. Refresh its software report and review the version."
        }
        ("native-install", "nextcloud_version_unknown") => {
            "Nextcloud's version file could not be read. Nothing was changed. Check version.php on the host."
        }
        ("native-install", "native_version_changed") => {
            "The installed version no longer matches this update. The program was not replaced. Refresh this host's software report and review the current version."
        }
        ("native-install", "native_version_requires_review") => {
            "This version change needs review: a prerelease, a downgrade or, for an automatic update, a major upgrade. Nothing was changed."
        }
        ("native-install", "native_activation_failed") => {
            "The update ran, but the new version or its service could not be verified afterwards. Check the application on its host and refresh its software report before retrying."
        }
        ("native-install", "native_recipe_changed") => {
            "The host tool registers this application differently from the dashboard. Nothing was changed. Update the host tool to the dashboard's release first."
        }
        ("apt-install", "apt_candidate_changed" | "apt_held") => {
            "The installed package, hold or repository candidate changed. Refresh this host's software report and review the current version."
        }
        ("apt-install", "apt_candidate_deferred") => {
            "The archive rolls this version out in phases and does not offer it to this host yet. Nothing was changed. It becomes an update again when the rollout reaches the host."
        }
        ("apt-install", "apt_local_build") => {
            "This update would replace a locally built package and drop its patch. Build a patched version of the new release instead."
        }
        ("apt-install", "apt_removal_required") => {
            "This package update would remove another installed package. Review the APT plan on the host."
        }
        ("apt-install", "apt_dependency_review") => APT_REVIEW,
        ("native-install", "adguard_home_readiness_failed") => {
            "The approved AdGuard Home version was installed. Its health check still failed after 60 seconds. Check the service and refresh its software report."
        }
        ("native-install", "loki_readiness_failed") => {
            "The approved Loki version was installed. Readiness did not pass within 60 seconds. Inspect the service and refresh its software report before retrying."
        }
        ("host-files-action", "host_catalog_changed") => {
            "The host tool changed after review. Check the configuration again."
        }
        ("host-files-action", "host_not_addressed") => {
            "Another host answered than the one this change was confirmed for. Nothing was changed."
        }
        ("host-files-action", "host_file_rejected") => {
            "The host's own validator rejected the new file. Nothing was changed. Check the file in the release against the host."
        }
        ("host-files-action", "host_file_not_guarded" | "host_file_previous_invalid") => {
            "The host has no such guarded file or no earlier copy of it. Check the host's configuration again."
        }
        ("host-files-action", "host_file_path_untrusted") => {
            "A directory above this file is a link or can be changed by an account other than root. Nothing was changed. Correct its owner and mode on the host."
        }
        ("host-files-action", "host_file_unit_failed") => {
            "The files were written. A unit did not start or reload afterwards. The host retries every 15 minutes; check the unit on the host if it keeps failing."
        }
        ("host-files-action", "host_unit_not_waiting") => {
            "The unit no longer waits for a restart. Check the host's configuration again."
        }
        ("host-files-action", "host_unit_not_active") => {
            "The unit was restarted and is not active. Check it on the host."
        }
        ("host-files-action", "host_files_waiting") => {
            "The other files were written. Some files wait for a program or group that is not installed on the host yet; the host retries every 15 minutes."
        }
        ("host-files-action", "host_systemd_unavailable") => {
            "systemd on the host did not answer a query. Nothing was changed. Check the host and try again."
        }
        ("host-files-action", "host_account_in_use") => {
            "The account still runs a process on the host. Nothing was removed."
        }
        (
            "host-files-action",
            "host_account_missing"
            | "host_account_not_retired"
            | "host_account_not_removed",
        ) => {
            "The account could not be removed or is no longer listed for removal. Check the host's configuration again."
        }
        ("docker-install", "container_changed") => {
            "The configured container or installed image changed. Refresh the software inventory before updating."
        }
        ("edge-security-control", "security_state_changed") => {
            "The status on Edge changed after it was reviewed: its mode, or which names were asked for from outside. Review the current status before trying again."
        }
        ("edge-security-control", "security_already_enforcing") => {
            "Edge is already blocking. Return to Observe before starting a new trial."
        }
        ("edge-security-control", "security_emergency_stop") => {
            "The emergency stop is set on Edge, or was set again after the status was read. Blocking stays off until an operator starts a trial that acknowledges the stop the current status shows."
        }
        ("edge-security-control", "security_scope_invalid") => {
            "Blocking needs at least one of the listed public names and no other name, and only lists the status shows."
        }
        ("edge-security-control", "security_duration_invalid") => {
            "The duration is outside the allowed range."
        }
        ("edge-security-control", "security_guard_missing") => {
            "The guard that returns Edge to Observe has not run in the last minute. Blocking stays unavailable until it runs."
        }
        ("edge-security-control", "security_detection_unavailable") => {
            "Edge has not read CrowdSec's detections in the last 90 seconds. Blocking stays unavailable until it does."
        }
        ("edge-security-control", "security_coverage_missing") => {
            "Edge has not read Traefik's access log in the last 90 seconds. Blocking stays unavailable until it does."
        }
        ("edge-security-control", "security_addresses_unknown") => {
            "Edge does not know the trusted proxies or the homelab's own public addresses right now, so it cannot tell which clients must never be blocked."
        }
        ("edge-security-control", "security_boot_unknown") => {
            "Edge could not read its boot ID, so blocking could outlive a restart. Nothing was changed."
        }
        ("edge-security-control", "security_edge_unreachable") => {
            "Traefik on Edge did not answer the probe on loopback, or already refused it. Nothing was changed."
        }
        ("edge-security-control", "security_enforcement_unverified") => {
            "Traefik did not confirm the block route. Edge is in Observe and nothing is blocked."
        }
        ("edge-security-control", "security_administration_unverified") => {
            "Auth or the dashboard did not answer as itself through Edge. Edge is in Observe and nothing is blocked. The Security section names the answer that was wrong."
        }
        ("edge-security-control", "security_not_in_trial") => {
            "No trial is running on Edge. Review the current status."
        }
        ("edge-security-control", "security_trial_expired") => {
            "The trial ended before it was confirmed. Edge returns to Observe."
        }
        ("edge-security-control", "security_traffic_unverified") => {
            "No request from outside the homelab was answered on a selected name during the trial. Open one of the apps from outside, for example on mobile data, then confirm again before the trial ends."
        }
        ("edge-security-control", "security_client_invalid") => {
            "The address is not one IPv4 or IPv6 address."
        }
        ("edge-security-control", "security_exemption_required") => {
            "An external list names this address, and a list names it again at every reading. Lift the block with an exemption."
        }
        ("edge-security-control", "security_lists_unavailable") => {
            "Edge could not read the lists CrowdSec holds. Nothing changed. Try again when the list status shows a recent reading."
        }
        ("edge-security-control", "security_traefik_unknown") => {
            "Edge could not tell which start of Traefik is running, so it cannot tell a restart from a changed route file. Blocking stays unavailable until it can."
        }
        ("edge-security-control", "security_host_files_missing") => {
            "Edge does not have this release's files for the security feature yet. Apply the host files for Edge, then run the setup again."
        }
        ("edge-security-control", "security_setup_version_missing") => {
            "CrowdSec is not installed on Edge, and its newest release could not be read from GitHub. Nothing changed. Run the setup again."
        }
        ("edge-security-control", "security_install_failed") => {
            "Edge could not download or verify CrowdSec. Nothing was started. Check Edge's access to GitHub, then run the setup again."
        }
        ("edge-security-control", "security_setup_failed") => {
            "The setup did not finish: CrowdSec or the two timers did not start. The checklist shows what is still open. Running the setup again is safe."
        }
        ("edge-security-control", "security_setup_incomplete") => {
            "CrowdSec does not answer on Edge. Finish the setup first."
        }
        ("edge-security-control", "security_detector_unhealthy") => {
            "CrowdSec did not answer after it was started again. Edge keeps detecting nothing until it does; the checklist shows the state. Nothing is blocked for this feature meanwhile."
        }
        ("edge-security-control", "security_central_unreachable") => {
            "CrowdSec could not register with its Central API. Nothing was kept and CrowdSec still reaches loopback only. Check that Edge can reach api.crowdsec.net over HTTPS."
        }
        ("edge-security-control", "security_exemptions_full") => {
            "Edge already holds 50 exemptions that have not run out. Remove one, or lift the block without an exemption."
        }
        ("edge-security-control", "security_busy") => {
            "Another change is still under way on Edge. Nothing changed. Try again when it has ended."
        }
        ("edge-security-control", "security_outcome_unrecorded") => {
            "The step ran to its end, but Edge could not record the result while another change was under way. The Security section shows what is in place. Run the step again if something is missing."
        }
        (
            "edge-security-control",
            "security_request_invalid"
            | "security_state_unreadable"
            | "security_write_failed"
            | "security_route_not_removed"
            | "security_random_unavailable"
            | "security_edge_only",
        ) => {
            "Edge could not carry out the change. Its guard keeps Edge in Observe when the saved state is unusable. Check the status again."
        }
        _ => return None,
    })
}

/// The registry package that supplies a release role.
pub fn release_package(role: &str) -> &str {
    match role {
        "mira" | "mira-browser" => "dashboard",
        other => other,
    }
}

/// Return the exact version of a pinned Homelab image for a known role.
pub fn release_image_version<'a>(
    repo: &str,
    role: &str,
    image: &'a str,
) -> Option<&'a str> {
    pinned_image_version(repo, release_package(role), image)
}

/// Read the exact tag only when the registry, repository, package and digest match.
pub fn pinned_image_version<'a>(
    repo: &str,
    package: &str,
    image: &'a str,
) -> Option<&'a str> {
    let (tag, digest) = image
        .strip_prefix(&format!("ghcr.io/{}/{package}:", repo.to_ascii_lowercase()))?
        .split_once("@sha256:")?;
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return None;
    }
    Some(tag)
}
