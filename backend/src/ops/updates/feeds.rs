use crate::{
    Error,
    ops::{dependencies::upstream, http::failed},
};
use semver::Version;
use serde_json::Value;

#[derive(serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub(in crate::ops) enum Upstream {
    AdguardHome,
    AdguardhomeSync,
    Alertmanager,
    Alloy,
    BlackboxExporter,
    Bun,
    CodeServer,
    Crowdsec,
    GithubCli,
    HomelabHost,
    Loki,
    Nextcloud,
    NextcloudApp,
    Node,
    NodeExporter,
    Nut,
    Pgadmin,
    Prometheus,
    PveExporter,
    RpiEeprom,
    SmartctlExporter,
    Traefik,
    Victoriametrics,
}

fn upstream_of(provider: &str) -> Option<Upstream> {
    <Upstream as serde::Deserialize>::deserialize(serde::de::value::StrDeserializer::<
        serde::de::value::Error,
    >::new(provider))
    .ok()
}
pub(super) fn known(provider: &str) -> bool {
    upstream_of(provider).is_some()
}
fn source(provider: &str) -> Option<&'static str> {
    Some(match upstream_of(provider)? {
        // The exporter's environment follows the lock in the repository, the
        // bootloader's images ship in the host's APT package, and Nextcloud's apps
        // come from its app store.
        Upstream::PveExporter | Upstream::RpiEeprom | Upstream::NextcloudApp => {
            return None;
        }
        Upstream::Bun => "https://api.github.com/repos/oven-sh/bun/releases/latest",
        Upstream::Node => "https://nodejs.org/dist/index.json",
        Upstream::GithubCli => "https://api.github.com/repos/cli/cli/releases/latest",
        Upstream::HomelabHost => {
            "https://api.github.com/repos/rajohan/homelab/releases/latest"
        }
        Upstream::AdguardHome => {
            "https://api.github.com/repos/AdguardTeam/AdGuardHome/releases/latest"
        }
        Upstream::AdguardhomeSync => {
            "https://api.github.com/repos/bakito/adguardhome-sync/releases/latest"
        }
        Upstream::NodeExporter => {
            "https://api.github.com/repos/prometheus/node_exporter/releases/latest"
        }
        Upstream::SmartctlExporter => {
            "https://api.github.com/repos/prometheus-community/smartctl_exporter/releases/latest"
        }
        Upstream::BlackboxExporter => {
            "https://api.github.com/repos/prometheus/blackbox_exporter/releases/latest"
        }
        Upstream::Prometheus => {
            "https://api.github.com/repos/prometheus/prometheus/releases/latest"
        }
        Upstream::Alertmanager => {
            "https://api.github.com/repos/prometheus/alertmanager/releases/latest"
        }
        Upstream::Victoriametrics => {
            "https://api.github.com/repos/VictoriaMetrics/VictoriaMetrics/releases/latest"
        }
        Upstream::Alloy => "https://api.github.com/repos/grafana/alloy/releases/latest",
        Upstream::Loki => "https://api.github.com/repos/grafana/loki/releases/latest",
        Upstream::Traefik => {
            "https://api.github.com/repos/traefik/traefik/releases/latest"
        }
        Upstream::Crowdsec => {
            "https://api.github.com/repos/crowdsecurity/crowdsec/releases/latest"
        }
        Upstream::Pgadmin => "https://pypi.org/pypi/pgadmin4/json",
        Upstream::Nextcloud => {
            "https://api.github.com/repos/nextcloud/server/releases?per_page=100"
        }
        Upstream::CodeServer => {
            "https://api.github.com/repos/coder/code-server/releases/latest"
        }
        Upstream::Nut => {
            "https://api.github.com/repos/networkupstools/nut/releases/latest"
        }
    })
}
fn version(raw: &str, short: bool) -> Result<Version, Error> {
    let raw = raw.strip_prefix('v').unwrap_or(raw);
    if short && super::regex!(r"^[0-9]+\.[0-9]+$").is_match(raw) {
        format!("{raw}.0").parse().map_err(|_| failed())
    } else {
        Version::parse(raw).map_err(|_| failed())
    }
}
fn stable(s: &str) -> Option<Version> {
    version(s, false)
        .ok()
        .filter(|v| v.pre.is_empty() && v.build.is_empty())
}

pub(super) fn compare(local: &str, remote: &str) -> &'static str {
    match (version(local, true), version(remote, false)) {
        (Ok(a), Ok(b)) if a.cmp_precedence(&b).is_lt() => "available",
        // A locked environment carries its lock's digest as build metadata: the same
        // release with other packages is an update too.
        (Ok(a), Ok(b))
            if a.cmp_precedence(&b).is_eq()
                && !b.build.is_empty()
                && a.build != b.build =>
        {
            "available"
        }
        (Ok(_), Ok(_)) => "current",
        _ => "unknown",
    }
}
/// Nextcloud's updater installs only what Nextcloud's update server offers an
/// installation, and that server rolls a release out gradually. The host asks it the way
/// an update does and reports the answer as `offered`: a version, `null` for none, or no
/// field when it could not ask. `item` arrives with the newest published release compared;
/// only an offered version stays available. A newer published release that the server
/// does not offer yet moves to `rollout`, and one that could not be confirmed is unknown.
pub(super) fn rollout(item: &mut Value) {
    let installed = item["installed"].as_str().unwrap_or("").to_owned();
    let published = item["available"]
        .as_str()
        .filter(|_| item["status"] == "available")
        .map(str::to_owned);
    match item.get("offered").cloned() {
        Some(Value::String(offered)) => {
            let status = compare(&installed, &offered);
            item["available"] = offered.into();
            item["status"] = status.into();
            item["candidateVerified"] = (status != "unknown").into();
        }
        offered => {
            if let Some(published) = published {
                item["available"] = Value::Null;
                item["status"] = "unknown".into();
                item["candidateVerified"] = false.into();
                if offered == Some(Value::Null) {
                    item["rollout"] = published.into();
                }
            }
        }
    }
}

pub(in crate::ops) async fn latest(
    provider: &str,
    installed: &str,
) -> Result<String, Error> {
    if provider == "pve-exporter" {
        return homelab_versions::exporter::available().ok_or_else(failed);
    }
    let url = source(provider).ok_or_else(failed)?;
    let data: Value = upstream(url, 2_000_000).await?;
    let raw = match provider {
        "nextcloud" => {
            let local = stable(installed).ok_or_else(failed)?;
            let rows = data
                .as_array()
                .filter(|r| r.len() <= 100)
                .ok_or_else(failed)?;
            let versions = rows
                .iter()
                .filter(|r| r["draft"] == false && r["prerelease"] == false)
                .filter_map(|r| r["tag_name"].as_str().and_then(stable))
                .collect::<Vec<_>>();
            let branch = versions
                .iter()
                .filter(|v| v.major == local.major)
                .max()
                .ok_or_else(failed)?;
            let result = if branch > &local {
                branch
            } else {
                versions
                    .iter()
                    .filter(|v| Some(v.major) == local.major.checked_add(1))
                    .max()
                    .unwrap_or(branch)
            };
            return Ok(result.to_string());
        }
        "node" => {
            let rows = data
                .as_array()
                .filter(|r| !r.is_empty() && r.len() <= 5000)
                .ok_or_else(failed)?;
            return rows
                .iter()
                .find_map(|r| r["version"].as_str().and_then(stable))
                .map(|v| v.to_string())
                .ok_or_else(failed);
        }
        "pgadmin" => data["info"]["version"].as_str(),
        "homelab-host" => {
            // A release exists before its packages are uploaded. Offer it once both archives are
            // there with the digest the installer verifies them against.
            let tag = data["tag_name"].as_str().ok_or_else(failed)?;
            let number = tag.strip_prefix('v').ok_or_else(failed)?;
            if data["draft"] != false
                || data["prerelease"] != false
                || !homelab_versions::product::parse(number)
                    .is_some_and(|v| v.build == homelab_versions::product::STABLE)
            {
                return Err(failed());
            }
            let published = ["amd64", "arm64"].iter().all(|arch| {
                let name = format!("homelab-host-{number}-linux-{arch}.tar.gz");
                data["assets"].as_array().is_some_and(|assets| {
                    assets.iter().any(|a| {
                        a["name"] == name.as_str()
                            && a["state"] == "uploaded"
                            && a["digest"]
                                .as_str()
                                .and_then(|d| d.strip_prefix("sha256:"))
                                .is_some_and(|d| {
                                    d.len() == 64
                                        && d.bytes().all(|b| b.is_ascii_hexdigit())
                                })
                    })
                })
            });
            if !published {
                return Ok(installed.to_owned());
            }
            Some(tag)
        }
        _ => data["tag_name"].as_str(),
    }
    .ok_or_else(failed)?;
    let raw = raw
        .strip_prefix("bun-v")
        .or_else(|| raw.strip_prefix("rust-v"))
        .unwrap_or(raw);
    Ok(version(raw, provider == "pgadmin")?.to_string())
}
