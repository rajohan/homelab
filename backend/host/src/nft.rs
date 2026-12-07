//! Loads one nft table that Homelab owns from its rules file, replacing the previous copy.
use crate::{Result, command};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};

const NFT: &str = "/usr/sbin/nft";

async fn nft(args: &[&str], input: Option<&[u8]>) -> Result<bool> {
    let prepared = command::prepared(NFT, args, true, None)?;
    let (status, _, _) =
        command::capture_command(prepared, input, Duration::from_secs(60)).await?;
    Ok(status.success())
}

pub(crate) async fn replace(family: &str, table: &str, file: &str) -> Result<Value> {
    let named = table.strip_prefix("homelab_").is_some_and(|rest| {
        !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
    });
    if !matches!(family, "inet" | "ip" | "ip6") || !named {
        return Err("invalid_nft_table".into());
    }
    let path = Path::new(file);
    if !path.starts_with("/etc") {
        return Err("invalid_nft_rules_path".into());
    }
    crate::files::owned_file(path)?;
    let rules = std::fs::read_to_string(path)?;
    // The file may only define the table this call replaces.
    let heading = format!("table {family} {table} {{");
    if rules.len() > 262_144
        || rules
            .lines()
            .filter(|line| line.starts_with("table "))
            .any(|line| line.trim_end() != heading)
        || !rules.lines().any(|line| line.trim_end() == heading)
    {
        return Err("invalid_nft_rules".into());
    }
    let exists = nft(&["list", "table", family, table], None).await?;
    let script = if exists {
        format!("delete table {family} {table}\n{rules}")
    } else {
        rules
    };
    if !nft(&["--check", "-f", "-"], Some(script.as_bytes())).await? {
        return Err("nft_rules_rejected".into());
    }
    if !nft(&["-f", "-"], Some(script.as_bytes())).await? {
        return Err("nft_rules_failed".into());
    }
    Ok(json!({"table":table,"family":family,"replaced":exists}))
}
