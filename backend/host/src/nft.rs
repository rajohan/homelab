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

/// The address of this AdGuard node, which the rules of `adguard_web` refer to. A file
/// that was rendered for no node or for another host is not loaded.
const NODE: [&str; 2] = [
    "define node_ipv4 = 10.77.10.12",
    "define node_ipv4 = 10.77.10.13",
];

pub(crate) async fn replace(family: &str, table: &str, file: &str) -> Result<Value> {
    let named = table == "adguard_web"
        || table.strip_prefix("homelab_").is_some_and(|rest| {
            !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        });
    if !matches!(family, "inet" | "ip" | "ip6") || !named {
        return Err("invalid_nft_table".into());
    }
    let path = Path::new(file);
    if !path.starts_with("/etc") {
        return Err("invalid_nft_rules_path".into());
    }
    // Only root may be able to change the file or any directory above it, and the rules
    // are read through the descriptor whose ownership was checked.
    crate::files::trusted_ancestors(path)?;
    let rules = String::from_utf8(crate::files::read(path, 262_144)?)?;
    // nft joins a line that ends in a backslash with the next one, which would hide a
    // directive from the line-by-line check below.
    if rules.contains('\\') {
        return Err("invalid_nft_rules".into());
    }
    // The file may only define the table this call replaces, and for `adguard_web` the
    // node address before it. Anything else at the top level is a command, and a command
    // can reach another table.
    let node = table == "adguard_web";
    let mut addresses = 0;
    let heading = format!("table {family} {table} {{");
    let mut depth = 0usize;
    let mut tables = 0;
    for line in rules.lines() {
        let mut quoted = false;
        let code = line
            .chars()
            .take_while(|c| {
                quoted ^= *c == '"';
                quoted || *c != '#'
            })
            .collect::<String>();
        let code = code.trim();
        if node && depth == 0 && tables == 0 && NODE.contains(&code) {
            addresses += 1;
            continue;
        }
        if depth == 0 && !code.is_empty() {
            if code != heading {
                return Err("invalid_nft_rules".into());
            }
            tables += 1;
        }
        // nft ends a word at any punctuation, a quote included. `include` reads another
        // file, a table with the owner flag disappears when nft exits, and a dormant
        // table is not evaluated.
        let mut words = code.split(|c: char| !c.is_ascii_alphanumeric() && c != '_');
        if words.any(|word| matches!(word, "include" | "owner" | "dormant")) {
            return Err("invalid_nft_rules".into());
        }
        let mut quoted = false;
        let mut closed = false;
        for c in code.chars() {
            // Nothing may follow the brace that closes the table.
            if closed && !c.is_whitespace() {
                return Err("invalid_nft_rules".into());
            }
            match c {
                '"' => quoted = !quoted,
                '{' if !quoted => depth += 1,
                '}' if !quoted => {
                    depth = depth.checked_sub(1).ok_or("invalid_nft_rules")?;
                    closed = depth == 0;
                }
                _ => {}
            }
        }
    }
    if tables != 1 || depth != 0 || addresses != usize::from(node) {
        return Err("invalid_nft_rules".into());
    }
    let exists = nft(&["list", "table", family, table], None).await?;
    // Creating the table first makes the delete succeed whether or not another loader
    // removed the table in the meantime, and nft commits the three steps as one change.
    let script =
        format!("add table {family} {table}\ndelete table {family} {table}\n{rules}");
    if !nft(&["--check", "-f", "-"], Some(script.as_bytes())).await? {
        return Err("nft_rules_rejected".into());
    }
    if !nft(&["-f", "-"], Some(script.as_bytes())).await?
        || !nft(&["list", "table", family, table], None).await?
    {
        return Err("nft_rules_failed".into());
    }
    Ok(json!({"table":table,"family":family,"replaced":exists}))
}
