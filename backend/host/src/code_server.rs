//! Set code-server's password from private JSON on standard input. The password is never
//! written anywhere: only its Argon2 hash reaches the configuration.
use crate::{Result, command, local};
use argon2::{Algorithm, Argon2, Params, PasswordHasher, Version};
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path, time::Duration};

const CONFIG: &str = "/etc/code-server/config.yaml";
const SYSTEMCTL: &str = "/usr/bin/systemctl";

type Document = BTreeMap<String, Value>;

fn parse(text: &str) -> Result<Document> {
    serde_saphyr::from_str(text).map_err(|_| "code_server_configuration".into())
}

/// Argon2id with the parameters code-server's previous hashes were made with (RFC 9106,
/// second recommended option).
fn hash(password: &str) -> Result<String> {
    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).map_err(|_| "code_server_hash")?;
    let params = Params::new(65_536, 3, 4, Some(32)).map_err(|_| "code_server_hash")?;
    Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_with_salt(password.as_bytes(), &salt)
        .map_err(|_| "code_server_hash")?
        .to_string())
}

/// `homelab-host code-server-password`, with `{"password": "..."}` on standard input.
pub(crate) async fn set_password() -> Result<()> {
    if !local::root() || crate::short_hostname()? != "main" {
        return Err("code_server_requires_root_on_main".into());
    }
    // Read as plain JSON: a typed read would quote an unexpected value in its error.
    let input: Value = crate::read_input().map_err(|_| "code_server_password_invalid")?;
    let Some(password) = input.get("password").and_then(Value::as_str) else {
        return Err("code_server_password_invalid".into());
    };
    let length = password.chars().count();
    if !(16..=256).contains(&length) || password.contains(['\0', '\r', '\n']) {
        return Err("code_server_password_invalid".into());
    }
    let path = Path::new(CONFIG);
    if !fs::symlink_metadata(path)?.is_file() {
        return Err("code_server_configuration".into());
    }
    let text = fs::read_to_string(path)?;
    let mut expected = parse(&text)?;
    if expected.get("bind-addr").and_then(Value::as_str) != Some("127.0.0.1:8080")
        || expected.get("auth").and_then(Value::as_str) != Some("password")
    {
        return Err("code_server_configuration".into());
    }
    let hashed = hash(password)?;
    expected.remove("password");
    expected.insert("hashed-password".to_owned(), hashed.clone().into());
    // Every other line stays as it is. The result is read back before it is installed, so
    // a layout this cannot edit line by line is refused instead of written.
    let mut updated = text
        .split_inclusive('\n')
        .filter(|line| {
            !line.starts_with("password:") && !line.starts_with("hashed-password:")
        })
        .collect::<String>();
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str(&format!("hashed-password: {hashed}\n"));
    if parse(&updated)? != expected {
        return Err("code_server_configuration_layout".into());
    }
    let group = local::gid("code-server").ok_or("code_server_group_missing")?;
    local::write(path, ".password-", updated.as_bytes(), 0o640, Some(group))?;
    let restart = ["try-restart", "code-server.service"];
    let (status, _) =
        command::capture_with_timeout(SYSTEMCTL, restart, false, Duration::from_secs(90))
            .await?;
    if !status.success() {
        return Err("code_server_restart_failed".into());
    }
    let initial = path.with_file_name("initial-password");
    if fs::symlink_metadata(&initial).is_ok_and(|info| info.is_file()) {
        fs::remove_file(initial)?;
    }
    println!(
        "Code-server password saved as an Argon2 hash. No other password was changed."
    );
    Ok(())
}
