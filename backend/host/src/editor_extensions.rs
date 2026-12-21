//! Limit code-server to reviewed, versioned changes. Existing installations
//! never become eligible for removal just because we updated their version.

use crate::{
    Result, command,
    editor_sync::{EXTENSIONS, ROOT, ensure, safe},
};
use homelab_versions::{
    editor::{FILE_LIMIT, MAX_EXTENSIONS, RETIRED, extension_id, version},
    editor_sync::{LEGACY, Outcome, Report, Request},
};
use reqwest_mcp::{Client, redirect::Policy};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
struct Installation {
    version: String,
    stamp: Option<u64>,
    directory: String,
}
type Inventory = BTreeMap<String, Installation>;

fn inventory(owner: u32) -> Result<Inventory> {
    safe(EXTENSIONS, true, owner)?;
    let file = format!("{EXTENSIONS}/extensions.json");
    ensure(
        safe(&file, false, owner)?.len() <= FILE_LIMIT as u64,
        "Extension index too large",
    )?;
    let entries: Vec<Value> = serde_json::from_slice(&fs::read(file)?)?;
    ensure(
        entries.len() <= MAX_EXTENSIONS * 2,
        "Invalid extension inventory",
    )?;
    let mut found = Inventory::new();
    for entry in entries {
        let id = entry
            .pointer("/identifier/id")
            .and_then(Value::as_str)
            .ok_or("Missing ID")?
            .to_ascii_lowercase();
        if id == RETIRED {
            continue;
        }
        let v = entry["version"].as_str().ok_or("Missing version")?;
        let stamp = entry
            .pointer("/metadata/installedTimestamp")
            .and_then(Value::as_u64)
            .filter(|v| *v > 0);
        let directory = entry["relativeLocation"].as_str().unwrap_or_default();
        let ext = Installation {
            version: v.into(),
            stamp,
            directory: directory.into(),
        };
        ensure(
            extension_id(&id) && version(v) && found.insert(id, ext).is_none(),
            "Invalid active extension",
        )?;
    }
    Ok(found)
}

fn no_bundle(record: &Value) -> bool {
    ["extensionPack", "bundledExtensions"].iter().all(|&key| {
        record
            .get(key)
            .is_none_or(|v| v.is_null() || v.as_array().is_some_and(Vec::is_empty))
    })
}

/// code-server can cascade an uninstall to every member of a pack. Check the
/// actual installed manifest, never just the registry's current description.
fn removable(owner: u32, id: &str, installation: &Installation) -> Result<bool> {
    let dir = &installation.directory;
    ensure(
        dir.to_ascii_lowercase()
            .starts_with(&format!("{id}-{}", installation.version))
            && dir
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')),
        "Unexpected extension directory",
    )?;
    let file = format!("{EXTENSIONS}/{dir}/package.json");
    ensure(
        safe(&file, false, owner)?.len() <= FILE_LIMIT as u64,
        "Manifest too large",
    )?;
    let manifest: Value = serde_json::from_slice(&fs::read(file)?)?;
    let name = manifest["name"].as_str().ok_or("Missing name")?;
    let publisher = manifest["publisher"].as_str().ok_or("Missing publisher")?;
    Ok(format!("{publisher}.{name}").eq_ignore_ascii_case(id)
        && manifest["version"] == installation.version
        && no_bundle(&manifest))
}

/// Only ask for one exact Open VSX version. Never fall back to another registry,
/// a similar name, or a release that would pull unapproved code onto Main.
async fn registry(client: &Client, id: &str, wanted: &str) -> Result<Option<Outcome>> {
    let (namespace, name) = id.split_once('.').ok_or("Invalid extension")?;
    let url = format!("https://open-vsx.org/api/{namespace}/{name}/{wanted}");
    let mut response = client.get(url).send().await?;
    if response.status().as_u16() == 404 {
        return Ok(Some(Outcome::Unavailable));
    }
    ensure(response.status().as_u16() == 200, "Registry unavailable")?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure(
            bytes.len() + chunk.len() <= FILE_LIMIT,
            "Registry response too large",
        )?;
        bytes.extend_from_slice(&chunk);
    }
    let record: Value = serde_json::from_slice(&bytes)?;
    ensure(
        record["name"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(name))
            && record["namespace"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case(namespace))
            && record["version"] == wanted
            && record["error"].is_null(),
        "Registry identity mismatch",
    )?;
    if !matches!(
        record["targetPlatform"].as_str(),
        None | Some("universal" | "linux-x64")
    ) || record["downloadable"] == false
    {
        return Ok(Some(Outcome::Unavailable));
    }
    if !no_bundle(&record)
        || ["extensionDependencies", "dependencies"].iter().any(|&k| {
            !record[k].is_null() && !record[k].as_array().is_some_and(Vec::is_empty)
        })
    {
        return Ok(Some(Outcome::Restricted));
    }
    Ok(None)
}

async fn change(id: &str, wanted: Option<&str>) -> Result<()> {
    ensure(
        extension_id(id) && wanted.is_none_or(version),
        "Invalid extension request",
    )?;
    let mut args = vec![
        "--config",
        "/etc/code-server/config.yaml",
        "--user-data-dir",
        ROOT,
        "--extensions-dir",
        EXTENSIONS,
    ];
    let spec;
    if let Some(v) = wanted {
        spec = format!("{id}@{v}");
        args.extend(["--install-extension", &spec, "--force"]);
    } else {
        args.extend(["--uninstall-extension", id]);
    }
    let mut cli = command::prepared("/usr/bin/code-server", args, false, None)?;
    cli.env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .env("HOME", "/srv/appdata/code-server")
        .env("LANG", "C.UTF-8");
    let (status, _, _) =
        command::capture_command(cli, None, Duration::from_secs(120)).await?;
    ensure(status.success(), "Extension command failed")
}

#[derive(Serialize, Deserialize)]
struct Deferred {
    wanted: Option<String>,
    outcome: Outcome,
    until: u64,
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Manager {
    activation: String,
    owned: Inventory,
    deferred: BTreeMap<String, Deferred>,
}

impl Manager {
    pub(super) async fn apply(
        &mut self,
        request: &Request,
        owner: u32,
    ) -> Result<Report> {
        if self.activation != request.activation {
            *self = Self {
                activation: request.activation.clone(),
                ..Self::default()
            };
        }
        let installed = inventory(owner)?;
        let extensions = &request.profile.extensions;
        let mut report = Report::default();
        let mut allowed = BTreeSet::new();
        for (id, decision) in &request.decisions {
            if *decision {
                allowed.insert(id.clone());
            }
        }
        if request.initial {
            for id in LEGACY {
                if !request.decisions.contains_key(id)
                    && extensions.contains_key(id)
                    && installed.contains_key(id)
                {
                    report.existing.push(id.to_owned());
                    allowed.insert(id.to_owned());
                }
            }
        }
        // A manual reinstall, even of the same version, breaks the ownership link.
        self.owned.retain(|id, was| {
            allowed.contains(id) && was.stamp.is_some() && installed.get(id) == Some(was)
        });
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        self.deferred.retain(|id, d| {
            allowed.contains(id)
                && d.until > now
                && extensions.get(id) == d.wanted.as_ref()
        });
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let client = Client::builder()
            .no_proxy()
            .https_only(true)
            .redirect(Policy::none())
            .timeout(Duration::from_secs(15))
            .user_agent("homelab-editor-sync")
            .build()?;
        let mut budget = 2;
        for id in allowed {
            let wanted = extensions.get(&id);
            let existing = installed.get(&id);
            if wanted.is_none() && !self.owned.contains_key(&id) {
                continue;
            }
            let outcome = if wanted == existing.map(|i| &i.version) {
                self.deferred.remove(&id);
                self.status(&id)
            } else if let Some(deferred) = self.deferred.get(&id) {
                deferred.outcome
            } else if budget == 0 {
                Outcome::Waiting
            } else {
                budget -= 1;
                let outcome = self
                    .update(&client, owner, &id, wanted.map(String::as_str), existing)
                    .await
                    .unwrap_or(Outcome::Failed);
                match outcome {
                    Outcome::Managed | Outcome::Installed if wanted.is_none() => {
                        report.uninstalled += 1;
                        continue;
                    }
                    Outcome::Managed | Outcome::Installed => report.installed += 1,
                    _ => {
                        let delay = if outcome == Outcome::Failed {
                            1_800
                        } else {
                            43_200
                        };
                        self.deferred.insert(
                            id.clone(),
                            Deferred {
                                wanted: wanted.cloned(),
                                outcome,
                                until: now + delay,
                            },
                        );
                    }
                }
                outcome
            };
            report.extensions.insert(id, outcome);
        }
        Ok(report)
    }

    fn status(&self, id: &str) -> Outcome {
        if self.owned.contains_key(id) {
            Outcome::Managed
        } else {
            Outcome::Installed
        }
    }

    async fn update(
        &mut self,
        client: &Client,
        owner: u32,
        id: &str,
        wanted: Option<&str>,
        previous: Option<&Installation>,
    ) -> Result<Outcome> {
        if let Some(v) = wanted {
            if let Some(outcome) = registry(client, id, v).await? {
                return Ok(outcome);
            }
        } else {
            let current = previous.ok_or("Missing extension")?;
            if self.owned.get(id) != Some(current) || !removable(owner, id, current)? {
                return Ok(Outcome::Restricted);
            }
        }
        ensure(
            inventory(owner)?.get(id) == previous,
            "Concurrent extension change",
        )?;
        change(id, wanted).await?;
        let after = inventory(owner)?;
        ensure(
            after.get(id).map(|e| e.version.as_str()) == wanted,
            "Extension not confirmed",
        )?;
        if let Some(ext) = after.get(id) {
            if (previous.is_none() || self.owned.contains_key(id)) && ext.stamp.is_some()
            {
                self.owned.insert(id.to_owned(), ext.clone());
            }
        } else {
            self.owned.remove(id);
        }
        Ok(self.status(id))
    }
}
