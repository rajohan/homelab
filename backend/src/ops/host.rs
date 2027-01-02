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
            | "backup-control"
            | "code-server-sync"
            | "docker-install"
            | "edge-security-control"
            | "edge-security-status"
            | "native-install"
            | "notification-policy"
            | "maintenance-state"
            | "maintenance-inspect"
            | "ha-maintenance-inspect"
            | "maintenance-submit"
            | "maintenance-status"
            | "software-inventory"
            | "ha-inventory"
            | "ha-install"
            | "host-files"
            | "host-files-action"
            | "release-inspect"
            | "release-stop-mira"
            | "release-status"
            | "release-submit"
    ) {
        return Err(Error::bad("Unknown host operation."));
    }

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
    .map_err(|_| no_confirmation())?;
    let mut input = child.stdin.take().ok_or_else(no_confirmation)?;
    let output = child.stdout.take().ok_or_else(no_confirmation)?;
    tokio::time::timeout(budget, async {
        let (status, data, _) = tokio::try_join!(
            async { child.wait().await.map_err(|_| no_confirmation()) },
            async {
                let mut data = Vec::new();
                output
                    .take(2_000_001)
                    .read_to_end(&mut data)
                    .await
                    .map_err(|_| no_confirmation())?;
                if data.len() > 2_000_000 {
                    return Err(no_confirmation());
                }
                Ok(data)
            },
            async {
                if !request.is_null() {
                    let body = serde_json::to_vec(request)?;
                    input
                        .write_all(&body)
                        .await
                        .map_err(|_| no_confirmation())?;
                }
                drop(input);
                Ok(())
            }
        )?;
        response(operation, status.code(), &data)
    })
    .await
    .map_err(|_| no_confirmation())?
}

fn no_confirmation() -> Error {
    Error::precondition("The configured host did not confirm the requested operation.")
}

fn response(operation: &str, status: Option<i32>, data: &[u8]) -> Result<Value, Error> {
    if status == Some(0) {
        return serde_json::from_slice(data).map_err(|_| no_confirmation());
    }
    if status == Some(1)
        && let Ok(reply) = serde_json::from_slice::<Value>(data)
    {
        if let Some(code) = reply["refused"].as_str()
            && homelab_versions::update_failure(operation, code).is_some()
        {
            return Ok(serde_json::json!({"refused":code}));
        }
        if operation == "release-inspect" && reply["refused"] == true {
            return Err(Error::conflict(
                "The release host refused the reviewed preparation.",
            ));
        }
    }
    Err(no_confirmation())
}
