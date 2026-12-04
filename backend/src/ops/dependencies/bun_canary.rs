use super::{Source, upstream};
use crate::{Error, ops::http::failed};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::{StreamExt, TryStreamExt, stream};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

async fn npm(name: &str, version: &str) -> Result<Value, Error> {
    let package = upstream(
        &format!("https://registry.npmjs.org/{name}/{version}"),
        262_144,
    )
    .await?;
    if package["name"] != name {
        return Err(failed());
    }
    Ok(package)
}

fn release(package: &Value) -> Result<&str, Error> {
    let version = package["version"].as_str().ok_or_else(failed)?;
    let platforms = &package["optionalDependencies"];
    let linux = platforms["@oven/bun-linux-x64"]
        .as_str()
        .ok_or_else(failed)?;
    if Source::BunCanary.version_key(version).is_none()
        || platforms["@oven/bun-windows-x64"] != linux
        || linux.split('+').next() != Some(version)
    {
        return Err(failed());
    }
    Ok(version)
}

pub(super) async fn latest() -> Result<String, Error> {
    Ok(release(&npm("bun", "canary").await?)?.into())
}

fn lock_metadata(package: &Value) -> Result<Value, Error> {
    let integrity = package["dist"]["integrity"].as_str().ok_or_else(failed)?;
    if !integrity
        .strip_prefix("sha512-")
        .and_then(|s| STANDARD.decode(s).ok())
        .is_some_and(|digest| digest.len() == 64)
    {
        return Err(failed());
    }
    let mut record = Map::new();
    for key in [
        "name",
        "version",
        "os",
        "cpu",
        "libc",
        "bin",
        "dependencies",
        "optionalDependencies",
    ] {
        if let Some(value) = package.get(key) {
            record.insert(key.into(), value.clone());
        }
    }
    record.insert("integrity".into(), json!(integrity));
    record.insert(
        "hasInstallScript".into(),
        json!(
            ["preinstall", "install", "postinstall"]
                .iter()
                .any(|name| package["scripts"][name].is_string())
        ),
    );
    Ok(Value::Object(record))
}

/// Supply exact registry records to the network-isolated source preparation workspace.
pub(super) async fn packages(version: &str) -> Result<Value, Error> {
    if Source::BunCanary.version_key(version).is_none() {
        return Err(Error::bad("Choose an exact Bun Canary release."));
    }
    let wrapper = npm("bun", version).await?;
    if release(&wrapper)? != version {
        return Err(failed());
    }
    let platforms = wrapper["optionalDependencies"]
        .as_object()
        .ok_or_else(failed)?;
    if platforms.len() > 24
        || platforms.iter().any(|(name, pin)| {
            !name.strip_prefix("@oven/bun-").is_some_and(|suffix| {
                !suffix.is_empty()
                    && suffix.len() <= 40
                    && suffix.bytes().all(|c| {
                        c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'
                    })
            }) || pin.as_str().and_then(|s| s.split('+').next()) != Some(version)
        })
    {
        return Err(failed());
    }
    let mut packages: BTreeMap<_, _> = stream::iter(platforms.keys().cloned())
        .map(|name| async move {
            let platform = npm(&name, version).await?;
            if platform["version"] != version {
                return Err(failed());
            }
            Ok((name, lock_metadata(&platform)?))
        })
        .buffer_unordered(4)
        .try_collect()
        .await?;
    packages.insert("bun".into(), lock_metadata(&wrapper)?);
    Ok(json!({ "version": version, "packages": packages }))
}
