use super::{Receipt, document};
use crate::{Result, command};
use base64::{Engine, engine::general_purpose::STANDARD};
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

pub(super) async fn require_mira() -> Result<()> {
    if api(&["user"], None).await?["login"] != "mira-2026" {
        return Err("publisher_requires_mira".into());
    }
    Ok(())
}

pub(super) async fn publish(receipt: &Receipt) -> Result<()> {
    let path = format!(
        "repos/rajohan/{}/contents/apps/{}/compose.yaml",
        receipt.repository, receipt.service
    );
    let file = api(&[&format!("{path}?ref=main")], None).await?;
    let size = file["size"]
        .as_u64()
        .filter(|size| *size <= 4096)
        .ok_or("invalid_public_compose")?;
    let sha = file["sha"]
        .as_str()
        .filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("invalid_public_blob")?;
    if file["type"] != "file" || file["encoding"] != "base64" {
        return Err("invalid_public_compose".into());
    }
    let content = file["content"]
        .as_str()
        .filter(|s| s.len() <= 8192)
        .ok_or("invalid_public_compose")?;
    let src = STANDARD.decode(content.replace(['\r', '\n'], ""))?;
    if src.len() as u64 != size {
        return Err("invalid_public_compose".into());
    }
    let text = std::str::from_utf8(&src)?;
    if let Some(updated) = document::update(text, receipt)? {
        let response=api(&["-X","PUT",&path],Some(json!({"message":format!("Update {} image pin",receipt.service),"branch":"main","sha":sha,"content":STANDARD.encode(updated)}))).await?;
        if response["commit"]["sha"]
            .as_str()
            .is_none_or(|s| s.len() != 40 || !s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err("unconfirmed_publication".into());
        }
    }
    Ok(())
}
