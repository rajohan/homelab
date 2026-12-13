//! Fixed local checks for the Homelab maintenance recipes. No command, URL or
//! resolver address is supplied by a dashboard action.
use super::{Location, SYSTEMCTL};
use crate::{Result, app_health, doh};
use std::time::Duration;

pub(crate) fn mains(status: &str) -> bool {
    let mut words = status.split_whitespace();
    words.clone().any(|s| s == "OL")
        && !words.any(|s| matches!(s, "OB" | "LB" | "FSD" | "OFF" | "ALARM"))
}

pub(crate) async fn run(check: &str) -> Result<()> {
    match check {
        "dns-local" => doh::check_database(std::net::Ipv4Addr::LOCALHOST),
        "dns-primary" => doh::check_database(doh::PRIMARY),
        "dns-reserve" => doh::check_database(doh::RESERVE),
        "sentinel-reboot" => {
            let status = Location::Local
                .run(&["/usr/bin/upsc", "apc@localhost", "ups.status"], 3)
                .await?;
            if !mains(&status) {
                return Err("ups_not_on_mains".into());
            }
            doh::check_database(doh::PRIMARY)
        }
        "keepalived" => {
            Location::Local
                .run(&[SYSTEMCTL, "is-active", "keepalived.service"], 5)
                .await?;
            doh::check_database(std::net::Ipv4Addr::LOCALHOST)
        }
        "pbs-idle" => {
            let text = Location::Local
                .run(
                    &[
                        "/usr/sbin/proxmox-backup-manager",
                        "task",
                        "list",
                        "--output-format",
                        "json",
                    ],
                    5,
                )
                .await?;
            if !serde_json::from_str::<Vec<serde::de::IgnoredAny>>(&text)?.is_empty() {
                return Err("pbs_tasks_active".into());
            }
            Ok(())
        }
        "monitor" => {
            http(&[
                "8428/health",
                "9093/-/ready",
                "3000/api/health",
                "3100/ready",
            ])
            .await
        }
        "edge" => http(&["3111/health/ready", "8082/ping"]).await,
        "nextcloud-web" => {
            if app_health::nextcloud_web().await? {
                Ok(())
            } else {
                Err("nextcloud_not_ready".into())
            }
        }
        _ => Err("unknown_maintenance_check".into()),
    }
}

async fn http(endpoints: &[&str]) -> Result<()> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let client = reqwest_mcp::Client::builder()
        .no_proxy()
        .redirect(reqwest_mcp::redirect::Policy::none())
        .timeout(Duration::from_secs(2))
        .build()?;
    for endpoint in endpoints {
        let response = client
            .get(format!("http://127.0.0.1:{endpoint}"))
            .send()
            .await?;
        if !response.status().is_success() {
            return Err("maintenance_http_not_ready".into());
        }
    }
    Ok(())
}
