use super::{Source, upstream};
use crate::{Error, ops::http::failed};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::{StreamExt, TryStreamExt, stream};
use serde_json::{Value, json};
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

#[derive(serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Package {
    name: String,
    version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    os: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cpu: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    libc: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bin: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dependencies: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    optional_dependencies: Option<Value>,
    integrity: String,
    has_install_script: bool,
}

fn lock_metadata(package: &Value) -> Result<Package, Error> {
    let integrity = package["dist"]["integrity"].as_str().ok_or_else(failed)?;
    if !integrity
        .strip_prefix("sha512-")
        .and_then(|s| STANDARD.decode(s).ok())
        .is_some_and(|digest| digest.len() == 64)
    {
        return Err(failed());
    }
    Ok(Package {
        name: package["name"].as_str().ok_or_else(failed)?.into(),
        version: package["version"].as_str().ok_or_else(failed)?.into(),
        os: package.get("os").cloned(),
        cpu: package.get("cpu").cloned(),
        libc: package.get("libc").cloned(),
        bin: package.get("bin").cloned(),
        dependencies: package.get("dependencies").cloned(),
        optional_dependencies: package.get("optionalDependencies").cloned(),
        integrity: integrity.into(),
        has_install_script: ["preinstall", "install", "postinstall"]
            .iter()
            .any(|name| package["scripts"][name].is_string()),
    })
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
    Ok(json!(super::Package::Bun {
        version: version.into(),
        packages
    }))
}
