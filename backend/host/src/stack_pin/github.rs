use super::{Receipt, document};
use crate::{Result, command};
use base64::{Engine, engine::general_purpose::STANDARD};
use homelab_versions::github::{blob_id, is_mira};
use serde_json::{Value, json};
use std::time::Duration;

async fn api(args: &[&str], payload: Option<Value>) -> Result<Value> {
    let mut gh = command::prepared(
        "/usr/local/bin/gh",
        ["api", "--hostname", "github.com"],
        false,
        None,
    )?;
    gh.args(args).env("GH_PROMPT_DISABLED", "1");
    for name in ["HOME", "GH_CONFIG_DIR", "GH_TOKEN", "GITHUB_TOKEN"] {
        if let Some(value) = std::env::var_os(name) {
            gh.env(name, value);
        }
    }
    let bytes = payload.as_ref().map(serde_json::to_vec).transpose()?;
    if bytes.is_some() {
        gh.args(["--input", "-"]);
    }
    let (status, output, _) =
        command::capture_command(gh, bytes.as_deref(), Duration::from_secs(45)).await?;
    if !status.success() {
        return Err("github_request_failed".into());
    }
    Ok(serde_json::from_str(&output)?)
}

pub(super) async fn publish(receipt: &Receipt) -> Result<()> {
    // A queue can span several repositories. Never reuse another receipt's identity check.
    if !is_mira(&api(&["user"], None).await?) {
        return Err("publisher_requires_mira".into());
    }
    let target = format!("apps/{}/compose.yaml", receipt.service);
    let path = format!("repos/rajohan/{}/contents/{target}", receipt.repository);
    let file = api(&[&format!("{path}?ref=main")], None).await?;
    let size = file["size"]
        .as_u64()
        .filter(|size| *size <= 4096)
        .ok_or("invalid_public_compose")?;
    let sha = file["sha"]
        .as_str()
        .filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("invalid_public_blob")?;
    if file["path"] != target || file["type"] != "file" || file["encoding"] != "base64" {
        return Err("invalid_public_compose".into());
    }
    let content = file["content"]
        .as_str()
        .filter(|s| s.len() <= 8192)
        .ok_or("invalid_public_compose")?;
    let src = STANDARD.decode(content.replace(['\r', '\n'], ""))?;
    if src.len() as u64 != size || blob_id(&src) != sha {
        return Err("invalid_public_compose".into());
    }
    let text = std::str::from_utf8(&src)?;
    if let Some(updated) = document::update(text, receipt)? {
        if updated.len() > 4096 {
            return Err("invalid_public_compose".into());
        }
        let body = json!({
            "message":format!("Update {} image pin",receipt.service),
            "branch":"main","sha":sha,"content":STANDARD.encode(&updated)
        });
        let response = api(&["-X", "PUT", &path], Some(body)).await?;
        if !confirmed(&response, &target, &updated) {
            return Err("unconfirmed_publication".into());
        }
    }
    Ok(())
}

fn confirmed(response: &Value, target: &str, updated: &str) -> bool {
    let file = &response["content"];
    file["type"] == "file"
        && file["path"] == target
        && file["sha"] == blob_id(updated.as_bytes())
        && response["commit"]["sha"]
            .as_str()
            .is_some_and(|s| crate::software::hex(s, 40))
}
