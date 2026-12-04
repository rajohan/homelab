use super::updates::config::Target;
use crate::Error;
use serde_json::Value;
use std::{process::Stdio, time::Duration};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Requests select a compiled, root-owned host operation. Only subcommand names from
/// this code enter the SSH command. Arguments and observed data use standard input.
pub(super) async fn call(
    target: &Target,
    operation: &str,
    request: &Value,
    budget: Duration,
) -> Result<Value, Error> {
    if !matches!(
        operation,
        "apt-inventory"
            | "apt-plan"
            | "apt-install"
            | "docker-install"
            | "native-install"
            | "maintenance-state"
            | "maintenance-inspect"
            | "ha-maintenance-inspect"
            | "maintenance-submit"
            | "maintenance-status"
            | "software-inventory"
            | "ha-inventory"
            | "ha-install"
            | "release-inspect"
            | "release-stop-mira"
            | "release-status"
            | "release-submit"
    ) {
        return Err(Error::bad("Unknown host operation."));
    }
    let failed = || {
        Error::precondition(
            "The configured host did not confirm the requested operation.",
        )
    };
    let remote = format!(
        "{} /usr/local/libexec/homelab-host {operation}",
        if target.sudo { "sudo -n --" } else { "exec" }
    );
    let mut child = crate::ssh::client(
        &target.host,
        target.port,
        &target.user,
        &target.identity_file,
        &target.known_hosts_file,
    )
    .arg(remote)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()
    .map_err(|_| failed())?;
    let mut input = child.stdin.take().ok_or_else(failed)?;
    let output = child.stdout.take().ok_or_else(failed)?;
    tokio::time::timeout(budget, async {
        let (status, data, _) = tokio::try_join!(
            async { child.wait().await.map_err(|_| failed()) },
            async {
                let mut data = Vec::new();
                output
                    .take(2_000_001)
                    .read_to_end(&mut data)
                    .await
                    .map_err(|_| failed())?;
                if data.len() > 2_000_000 {
                    return Err(failed());
                }
                Ok(data)
            },
            async {
                if !request.is_null() {
                    let body = serde_json::to_vec(request)?;
                    input.write_all(&body).await.map_err(|_| failed())?;
                }
                drop(input);
                Ok(())
            }
        )?;
        if !status.success() {
            if operation == "release-inspect"
                && status.code() == Some(1)
                && serde_json::from_slice::<Value>(&data)
                    .is_ok_and(|reply| reply["refused"] == true)
            {
                return Err(Error::conflict(
                    "The release host refused the reviewed preparation.",
                ));
            }
            return Err(failed());
        }
        serde_json::from_slice(&data).map_err(|_| failed())
    })
    .await
    .map_err(|_| failed())?
}
