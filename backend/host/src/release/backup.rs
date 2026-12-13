use super::*;
use percent_encoding::percent_decode_str;
use std::process::Command;
use url::{Host, Url};

const INVALID: &str = "backup_configuration";

fn valid_text(value: &str) -> bool {
    !value.is_empty() && value.len() <= 8192 && !value.contains(['\0', '\r', '\n'])
}
fn decoded(s: &str) -> Result<String> {
    let v = percent_decode_str(s).decode_utf8().map_err(|_| INVALID)?;
    if !valid_text(&v) {
        return Err(INVALID.into());
    }
    Ok(v.into_owned())
}

/// Keep passwords out of argv and pass only libpq settings selected by the operator.
fn database_env(
    raw: &str,
    root: Option<String>,
) -> Result<BTreeMap<&'static str, String>> {
    if !valid_text(raw)
        || raw.bytes().enumerate().any(|(i, b)| {
            b == b'%'
                && !raw
                    .as_bytes()
                    .get(i + 1..i + 3)
                    .is_some_and(|p| p.iter().all(u8::is_ascii_hexdigit))
        })
    {
        return Err(INVALID.into());
    }
    let url = Url::parse(raw).map_err(|_| INVALID)?;
    if !matches!(url.scheme(), "postgres" | "postgresql") || url.fragment().is_some() {
        return Err(INVALID.into());
    }
    let host = match url.host().ok_or(INVALID)? {
        Host::Domain(v) => v.to_owned(),
        Host::Ipv4(v) => v.to_string(),
        Host::Ipv6(v) => v.to_string(),
    };
    let mut env = BTreeMap::from([
        ("PATH", "/usr/bin:/bin".into()),
        ("LC_ALL", "C".into()),
        ("PGHOST", host),
        ("PGPORT", url.port().unwrap_or(5432).to_string()),
        ("PGUSER", decoded(url.username())?),
        (
            "PGDATABASE",
            decoded(url.path().strip_prefix('/').ok_or(INVALID)?)?,
        ),
    ]);
    if let Some(password) = url.password() {
        env.insert("PGPASSWORD", decoded(password)?);
    }
    for (key, value) in url.query_pairs() {
        let name = match key.as_ref() {
            "sslmode" => "PGSSLMODE",
            "sslrootcert" => "PGSSLROOTCERT",
            "sslcert" => "PGSSLCERT",
            "sslkey" => "PGSSLKEY",
            "channel_binding" => "PGCHANNELBINDING",
            "connect_timeout" => "PGCONNECT_TIMEOUT",
            _ => return Err(INVALID.into()),
        };
        if !valid_text(&value) || env.insert(name, value.into_owned()).is_some() {
            return Err(INVALID.into());
        }
    }
    if let Some(root) = root {
        env.entry("PGSSLROOTCERT").or_insert(root);
    }
    let timeout = env
        .entry("PGCONNECT_TIMEOUT")
        .or_insert_with(|| "10".to_owned());
    if !timeout.bytes().all(|b| b.is_ascii_digit())
        || !timeout.parse::<u8>().is_ok_and(|t| (1..=30).contains(&t))
        || !env.values().all(|v| valid_text(v))
    {
        return Err(INVALID.into());
    }
    Ok(env)
}

pub fn dump(database: &str) -> Result<()> {
    let key = match database {
        "dashboard" => "HOMELAB_DASHBOARD_DATABASE_URL",
        "auth" => "HOMELAB_AUTH_DATABASE_URL",
        _ => return Err(INVALID.into()),
    };
    let env = database_env(
        &std::env::var(key).map_err(|_| INVALID)?,
        std::env::var("PGSSLROOTCERT").ok(),
    )?;
    let mut command = Command::new("/usr/bin/pg_dump");
    // Preserve object grants, including Dashboard access to the vectors schema.
    command.arg("--format=custom").env_clear().envs(env);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        Err(command.exec().into())
    }
    #[cfg(not(unix))]
    {
        Err("release_backup_requires_linux".into())
    }
}
