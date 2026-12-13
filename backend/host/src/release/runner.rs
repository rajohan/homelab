use super::*;
use std::{collections::BTreeSet, fs, io::Read};
mod auth;
mod configuration;
use configuration::{Documents, Environment, replace_images};

struct Journal<'a> {
    dir: &'a Path,
    value: Value,
    bytes: Vec<u8>,
}
impl Journal<'_> {
    fn phase(&mut self, name: &str, fields: Value) -> Result<()> {
        let mut value = self.value.clone();
        value["phase"] = name.into();
        for (k, v) in fields.as_object().ok_or("operation_invalid")? {
            value[k] = v.clone();
        }
        journal::save(self.dir, &mut value, Some(&self.bytes))?;
        self.bytes = serde_json::to_vec(&value)?;
        self.value = value;
        Ok(())
    }
}

impl Recipe {
    async fn units_action(&self, action: &str, units: &[String]) -> Result<()> {
        let mut cmd = vec!["/usr/bin/systemctl".to_owned(), action.to_owned()];
        cmd.extend_from_slice(units);
        self.execute(&cmd, 120).await
    }
    async fn stopped(&self, proxies_running: bool) -> Result<()> {
        for service in &self.services {
            if proxies_running && service.app == "mira-browser-proxy" {
                continue;
            }
            if self.container(&service.name).await?["running"] != false {
                return Err("stop_verification".into());
            }
        }
        Ok(())
    }
    async fn healthy(&self, wanted: &Value, proxies_only: bool) -> Result<Value> {
        let attempt = || async {
            let mut result = Map::new();
            for s in &self.services {
                if proxies_only && s.app != "mira-browser-proxy" {
                    continue;
                }
                let c = self.container(&s.name).await?;
                if c["running"] != true
                    || c["health"] != "healthy"
                    || ["image", "imageId"]
                        .iter()
                        .any(|k| c[k] != wanted[&s.name][k])
                {
                    return Err("service_verification".into());
                }
                result.insert(s.name.clone(), c);
            }
            let units = if proxies_only {
                &self.browser_proxy_units
            } else {
                &self.units
            };
            for u in units {
                if self.unit(u).await?["active"] != "active" {
                    return Err("service_verification".into());
                }
            }
            Ok::<Value, Box<dyn std::error::Error + Send + Sync>>(Value::Object(result))
        };
        tokio::time::timeout(Duration::from_secs(120), async {
            loop {
                if let Ok(observed) = attempt().await {
                    return observed;
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        })
        .await
        .map_err(|_| "service_verification".into())
    }
}
fn command_line(configured: &[String], release: &Release<'_>) -> Result<Vec<String>> {
    let mut cmd = Vec::with_capacity(configured.len());
    for word in configured {
        let resolved = match word.as_str() {
            "{runner}" => "/usr/local/libexec/homelab-host",
            "{image}" => release
                .images
                .get("dashboard")
                .ok_or("release_incomplete")?,
            "{authImage}" => release.images.get("auth").ok_or("release_incomplete")?,
            value => value,
        };
        cmd.push(resolved.to_owned());
    }
    Ok(cmd)
}
async fn backup(target: &Recipe, dir: &Path, release: &Release<'_>) -> Result<()> {
    let path = dir.join("database.dump");
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let dest = opts.open(&path)?;
    fs::File::open(dir)?.sync_all()?;
    let cmd = command_line(&target.backup_command, release)?;
    let (exe, args) = cmd.split_first().ok_or("backup_configuration")?;
    command::backup_to(exe, args, &target.directory, dest).await?;
    files::private_file(&path)?;
    let mut magic = [0; 5];
    if fs::File::open(&path)?.read_exact(&mut magic).is_err() || &magic != b"PGDMP" {
        return Err("backup_verification".into());
    }
    let args = crate::backup::ARCHIVE_READ_FLAGS
        .into_iter()
        .chain([path.to_str().ok_or("path_changed")?]);
    let (status, diagnostics) = command::capture_with_timeout(
        "/usr/bin/pg_restore",
        args,
        true,
        Duration::from_secs(180),
    )
    .await?;
    if !status.success() || !diagnostics.is_empty() {
        return Err("backup_verification".into());
    }
    Ok(())
}

async fn pull(target: &Recipe, release: &Release<'_>) -> Result<(Value, Value)> {
    let mut apps: BTreeSet<_> = target.services.iter().map(|s| s.app.as_str()).collect();
    if target.browser_config_file.is_some() {
        apps.insert("mira-browser");
    }
    if target.local_code_config_file.is_some() {
        apps.insert("code-check");
    }
    let mut identities = Map::new();
    for app in apps {
        let reference = *release.images.get(app).ok_or("release_incomplete")?;
        target
            .execute(
                &[
                    "/usr/bin/docker".into(),
                    "pull".into(),
                    "--platform=linux/amd64".into(),
                    reference.into(),
                ],
                300,
            )
            .await?;
        identities.insert(
            app.to_owned(),
            target.image_identity(reference, release).await?.into(),
        );
    }
    let mut wanted = Map::new();
    for s in &target.services {
        wanted.insert(
            s.name.clone(),
            json!({"image":release.images[s.app.as_str()],"imageId":identities[&s.app]}),
        );
    }
    Ok((identities.into(), wanted.into()))
}

struct Change<'a> {
    target: &'a Recipe,
    approval: &'a Value,
    config: Value,
    desired: Value,
    compose: Vec<u8>,
    names: Environment,
    docs: Documents,
    bindings: Vec<browser::Binding>,
    runtimes: Value,
}
impl<'a> Change<'a> {
    async fn prepare(
        dir: &Path,
        (target, recipe): (&'a Recipe, &Value),
        release: &Release<'_>,
        approval: &'a Value,
        images: &Value,
    ) -> Result<Self> {
        let config = target.config().await?;
        if json_hash(&config)? != approval["configHash"] {
            return Err("configuration_changed".into());
        }
        let docs = Documents::capture(target, dir, approval)?;
        let (compose, desired, names) = match &target.compose_source {
            // The release carries the whole file, so nothing of the installed one is kept.
            Some(site) => {
                let compose = target.sourced(site, release).await?;
                let desired = target.candidate(dir, &compose, release).await?;
                configuration::same_recipe(&target.id, recipe, &desired)?;
                Environment::listed(target, release, &config, &desired).await?;
                (compose, desired, Environment::default())
            }
            None => {
                let original = &docs.files["compose"].original;
                let (compose, desired) =
                    replace_images(original, &config, target, release)?;
                let mut names = Environment::plan(target, release, &config).await?;
                let compose = names.apply(&compose)?;
                eprintln!(
                    "{}",
                    json!({"level":"info","message":"Environment names follow the release","names":names.summary()})
                );
                (compose, desired, names)
            }
        };
        let mut runtimes = docs.original_runtimes()?;
        let mut bindings = vec![];
        if runtimes.get("browser").is_some() {
            bindings = browser::bindings(
                target,
                &runtimes["browser"],
                runtimes.get("code"),
                &approval["containers"],
            )?;
            browser::check_candidate(&bindings, &config, &desired)?;
            runtimes["browser"]["imageId"] = images["mira-browser"].clone();
            if let Some(c) = runtimes.get_mut("code") {
                let mut previous = Map::new();
                for k in ["kind", "owner", "hostId", "imageId", "egress"] {
                    previous.insert(k.into(), c[k].clone());
                }
                c["releasePreviousBinding"] = previous.into();
                c["imageId"] = images["code-check"].clone();
            }
        }
        Ok(Self {
            target,
            approval,
            config,
            desired,
            compose,
            names,
            docs,
            bindings,
            runtimes,
        })
    }

    async fn start(&mut self, wanted: &Value, runtimes: &mut Value) -> Result<Value> {
        if !self.bindings.is_empty() {
            self.target
                .units_action("start", &self.target.browser_proxy_units)
                .await?;
            let proxies = self.target.healthy(wanted, true).await?;
            self.target.stopped(true).await?;
            let slots =
                browser::inspect_slots(self.target, &self.bindings, &proxies, false)
                    .await?;
            configuration::rebind(runtimes, &slots)?;
            self.docs.write_runtimes(runtimes)?;
        }
        self.target
            .units_action("start", &self.target.units)
            .await?;
        let observed = self.target.healthy(wanted, false).await?;
        if !self.bindings.is_empty() {
            let mut checked = runtimes.clone();
            configuration::rebind(
                &mut checked,
                &browser::inspect_slots(self.target, &self.bindings, &observed, false)
                    .await?,
            )?;
            if checked != *runtimes {
                return Err("browser_proxy_verification".into());
            }
        }
        self.docs.verify()?;
        Ok(observed)
    }
    async fn recover(&mut self) -> Result<()> {
        if !self.bindings.is_empty() {
            self.target.units_action("stop", &self.target.units).await?;
            self.target.stopped(false).await?;
        }
        self.docs.restore()?;
        let mut runtimes = self.docs.original_runtimes()?;
        self.start(&self.approval["containers"], &mut runtimes)
            .await?;
        if self.target.config().await? != self.config {
            return Err("configuration_changed".into());
        }
        Ok(())
    }

    async fn replace(
        &mut self,
        j: &mut Journal<'_>,
        release: &Release<'_>,
        wanted: &Value,
    ) -> Result<Value> {
        j.phase("stopping", json!({"changesStarted":true}))?;
        self.target.units_action("stop", &self.target.units).await?;
        self.target.stopped(false).await?;
        j.phase("backup", json!({}))?;
        backup(self.target, j.dir, release).await?;
        j.phase("configuring", json!({}))?;
        self.docs.write("compose", &self.compose)?;
        self.docs.write_runtimes(&self.runtimes)?;
        if !self
            .names
            .matches(&self.target.config().await?, &self.desired)
        {
            return Err("configuration_changed".into());
        }
        j.phase("migrating", json!({"migrationStarted":true}))?;
        self.target
            .execute(&command_line(&self.target.migrate_command, release)?, 300)
            .await?;
        j.phase("starting", json!({}))?;
        let mut runtimes = self.runtimes.clone();
        let observed = self.start(wanted, &mut runtimes).await?;
        j.phase("verifying", json!({}))?;
        if !self
            .names
            .matches(&self.target.config().await?, &self.desired)
        {
            return Err("configuration_changed".into());
        }
        Ok(observed)
    }
}

pub(super) async fn verify_restoration(
    target: &Recipe,
    dir: &Path,
    before: &Value,
) -> Result<()> {
    if bytes_hash(&files::read(&target.compose_file, 2_000_000)?) != before["composeHash"]
        || json_hash(&target.config().await?)? != before["configHash"]
    {
        return Err("configuration_changed".into());
    }
    let observed = target.healthy(&before["containers"], false).await?;
    let mut current = json!({});
    let mut originals = json!({});
    for (name, key, path) in [
        (
            "browser",
            "browserHash",
            target.browser_config_file.as_ref(),
        ),
        ("code", "codeHash", target.local_code_config_file.as_ref()),
    ] {
        let Some(path) = path else { continue };
        let bytes = files::read(path, 2_000_000)?;
        current[name] = serde_json::from_slice(&bytes)?;
        let saved = dir.join(format!("{name}.before"));
        let original = match std::fs::symlink_metadata(&saved) {
            Ok(_) => files::read(&saved, 2_000_000)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => bytes,
            Err(e) => return Err(e.into()),
        };
        if bytes_hash(&original) != before[key] {
            return Err("configuration_changed".into());
        }
        originals[name] = serde_json::from_slice(&original)?;
    }
    if originals.get("browser").is_some() {
        let bindings = browser::bindings(
            target,
            &originals["browser"],
            originals.get("code"),
            &before["containers"],
        )?;
        let slots = browser::inspect_slots(target, &bindings, &observed, false).await?;
        configuration::rebind(&mut originals, &slots)?;
    }
    if originals != current {
        return Err("configuration_changed".into());
    }
    Ok(())
}

pub(super) async fn install(
    dir: &Path,
    authorized: (&Recipe, &Value),
    hash: &str,
    release: &Release<'_>,
    approval: &Value,
    receipt: Value,
) -> Result<()> {
    let bytes = files::read(&dir.join("status.json"), 65_536)?;
    if serde_json::from_slice::<Value>(&bytes)? != receipt {
        return Err("operation_changed".into());
    }
    let target = authorized.0;
    let mut j = Journal {
        dir,
        bytes,
        value: receipt,
    };
    let mut change = None;
    let result: Result<Value> = async {
        j.phase("checking", json!({}))?;
        journal::preflight(hash, release.value, approval).await?;
        j.phase("pulling", json!({}))?;
        let (images, wanted) = pull(target, release).await?;
        journal::preflight(hash, release.value, approval).await?;
        let plan = Change::prepare(dir, authorized, release, approval, &images).await?;
        target.check_auth(release, &plan.config).await?;
        change.insert(plan).replace(&mut j, release, &wanted).await
    }
    .await;
    match result {
        Ok(observed) => j.phase(
            "complete",
            json!({
                "state": "succeeded",
                "version": release.value["version"],
                "revision": release.value["revision"],
                "containers": observed
            }),
        ),
        Err(error) => {
            let recovered = if j.value["changesStarted"] == false {
                true
            } else if j.value["migrationStarted"] == false
                && let Some(plan) = change.as_mut()
            {
                plan.recover().await.is_ok()
            } else {
                false
            };
            let mut fields = json!({
                "state": "failed",
                "recovered": recovered,
                "code": failure_code(error.as_ref())
            });
            if let Some(reason) = error
                .downcast_ref::<auth::Refused>()
                .and_then(|r| r.0.as_deref())
            {
                fields["reason"] = reason.into();
            }
            j.phase("failed", fields)
        }
    }
}

/// Only approved codes can leave the host. Never include command output in a receipt.
fn failure_code(error: &(dyn std::error::Error + Send + Sync + 'static)) -> &'static str {
    match error.downcast_ref::<command::Limit>() {
        Some(command::Limit::Output) => return "command_output_limit",
        Some(command::Limit::Timeout) => return "command_timeout",
        None => {}
    }
    const CODES: &[&str] = &[
        "backup_size_limit",
        "backup_space",
        "backup_verification",
        "service_verification",
        "configuration_changed",
        "confirmation_changed",
        "image_verification",
        "browser_proxy_verification",
        "browser_proxy_mapping",
        "stop_verification",
        "release_not_newer",
        "configuration_ambiguous",
        "auth_configuration",
        "compose_source",
        "compose_source_names",
        "release_recipe",
    ];
    let message = error.to_string();
    CODES
        .iter()
        .copied()
        .find(|&code| code == message)
        .unwrap_or("operation_failed")
}
