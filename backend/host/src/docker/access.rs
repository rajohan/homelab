//! Publishes whether the authenticated Docker proxy on Main runs and when its
//! certificates expire. Only public certificate metadata is read, never a key.
use crate::{Result, command};
use std::{fmt::Write, path::Path};

const OUTPUT: &str =
    "/var/lib/node_exporter/textfile_collector/homelab-docker-access.prom";

pub(crate) async fn publish() -> Result<()> {
    let (active, _) = command::capture(
        "/usr/bin/systemctl",
        ["is-active", "--quiet", "homelab-docker-access.service"],
        false,
    )
    .await?;
    let mut text = format!(
        "# HELP homelab_docker_access_up Local authenticated Docker proxy service state.\n\
         # TYPE homelab_docker_access_up gauge\n\
         homelab_docker_access_up {}\n\
         # HELP homelab_docker_access_certificate_expires_timestamp_seconds Private integration certificate expiry.\n\
         # TYPE homelab_docker_access_certificate_expires_timestamp_seconds gauge\n",
        u8::from(active.success())
    );
    for role in ["server", "client"] {
        let file = format!("/run/homelab-secrets/docker-main-{role}-cert");
        let (status, printed) = command::capture(
            "/usr/bin/openssl",
            ["x509", "-in", &file, "-noout", "-enddate"],
            false,
        )
        .await?;
        // Printed as `notAfter=Feb  6 10:59:40 2027 GMT`.
        let end = printed
            .trim()
            .strip_prefix("notAfter=")
            .filter(|_| status.success())
            .ok_or("docker_access_certificate")?
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let expires =
            chrono::NaiveDateTime::parse_from_str(&end, "%b %d %H:%M:%S %Y GMT")?
                .and_utc()
                .timestamp();
        writeln!(
            text,
            "homelab_docker_access_certificate_expires_timestamp_seconds{{certificate=\"{role}\"}} {expires}"
        )?;
    }
    crate::metrics::publish_textfile(Path::new(OUTPUT), &text)
}
