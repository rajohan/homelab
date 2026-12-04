use crate::{
    Error,
    ops::{dependencies::upstream, http::failed},
};
use semver::Version;
use serde_json::Value;

pub(super) fn source(provider: &str) -> Option<&'static str> {
    Some(match provider {
        "bun" => "https://api.github.com/repos/oven-sh/bun/releases/latest",
        "node" => "https://nodejs.org/dist/index.json",
        "openclaw" => "https://registry.npmjs.org/openclaw/latest",
        "github-cli" => "https://api.github.com/repos/cli/cli/releases/latest",
        "adguard-home" => {
            "https://api.github.com/repos/AdguardTeam/AdGuardHome/releases/latest"
        }
        "adguardhome-sync" => {
            "https://api.github.com/repos/bakito/adguardhome-sync/releases/latest"
        }
        "node-exporter" => {
            "https://api.github.com/repos/prometheus/node_exporter/releases/latest"
        }
        "smartctl-exporter" => {
            "https://api.github.com/repos/prometheus-community/smartctl_exporter/releases/latest"
        }
        "blackbox-exporter" => {
            "https://api.github.com/repos/prometheus/blackbox_exporter/releases/latest"
        }
        "alertmanager" => {
            "https://api.github.com/repos/prometheus/alertmanager/releases/latest"
        }
        "victoriametrics" => {
            "https://api.github.com/repos/VictoriaMetrics/VictoriaMetrics/releases/latest"
        }
        "alloy" => "https://api.github.com/repos/grafana/alloy/releases/latest",
        "loki" => "https://api.github.com/repos/grafana/loki/releases/latest",
        "traefik" => "https://api.github.com/repos/traefik/traefik/releases/latest",
        "pve-exporter" => "https://pypi.org/pypi/prometheus-pve-exporter/json",
        "pgadmin" => "https://pypi.org/pypi/pgadmin4/json",
        "nextcloud" => {
            "https://api.github.com/repos/nextcloud/server/releases?per_page=100"
        }
        "code-server" => "https://api.github.com/repos/coder/code-server/releases/latest",
        "codex" => "https://api.github.com/repos/openai/codex/releases/latest",
        _ => return None,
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
        _ => data["tag_name"].as_str(),
    }
    .ok_or_else(failed)?;
    let raw = raw
        .strip_prefix("bun-v")
        .or_else(|| raw.strip_prefix("rust-v"))
        .unwrap_or(raw);
    Ok(version(raw, provider == "pgadmin")?.to_string())
}
