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
    Codex,
    GithubCli,
    HomelabHost,
    Loki,
    Nextcloud,
    Node,
    NodeExporter,
    Nut,
    Openclaw,
    Pgadmin,
    Prometheus,
    PveExporter,
    SmartctlExporter,
    Traefik,
    Victoriametrics,
}

pub(super) fn source(provider: &str) -> Option<&'static str> {
    let provider = <Upstream as serde::Deserialize>::deserialize(
        serde::de::value::StrDeserializer::<serde::de::value::Error>::new(provider),
    )
    .ok()?;
    Some(match provider {
        Upstream::Bun => "https://api.github.com/repos/oven-sh/bun/releases/latest",
        Upstream::Node => "https://nodejs.org/dist/index.json",
        Upstream::Openclaw => "https://registry.npmjs.org/openclaw/latest",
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
        Upstream::PveExporter => "https://pypi.org/pypi/prometheus-pve-exporter/json",
        Upstream::Pgadmin => "https://pypi.org/pypi/pgadmin4/json",
        Upstream::Nextcloud => {
            "https://api.github.com/repos/nextcloud/server/releases?per_page=100"
        }
        Upstream::CodeServer => {
            "https://api.github.com/repos/coder/code-server/releases/latest"
        }
        Upstream::Codex => "https://api.github.com/repos/openai/codex/releases/latest",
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
        (Ok(_), Ok(_)) => "current",
        _ => "unknown",
    }
}
pub(super) async fn latest(provider: &str, installed: &str) -> Result<String, Error> {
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
        "pve-exporter" | "pgadmin" => data["info"]["version"].as_str(),
        "openclaw" => data["version"].as_str(),
        "homelab-host" => {
            // A release exists before its packages are uploaded. Offer it once both archives are
            // there with the digest the installer verifies them against.
            let tag = data["tag_name"].as_str().ok_or_else(failed)?;
            let number = tag.strip_prefix('v').unwrap_or(tag);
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
