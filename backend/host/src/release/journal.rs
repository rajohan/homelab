use super::*;
use std::{fs, io};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Submit {
    id: String,
    target_hash: String,
    release: Value,
    expected: Value,
    deadline: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Lookup {
    id: String,
    target_hash: String,
}

fn operation_id(v: &str) -> bool {
    v.len() == 36
        && v.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
            }
        })
}

fn location(t: &Recipe, id: &str) -> Result<PathBuf> {
    if !operation_id(id) {
        return Err("operation_invalid".into());
    }
    files::directory(&t.state_directory, true)?;
    Ok(t.state_directory.join(id))
}
fn exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
fn private_dir(path: &Path) -> Result<()> {
    let mut opts = fs::DirBuilder::new();
    opts.recursive(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        opts.mode(0o700);
    }
    opts.create(path)?;
    fs::File::open(path.parent().ok_or("path_changed")?)?.sync_all()?;
    files::directory(path, true)
}
fn read_journal(dir: &Path) -> Result<(Value, Value)> {
    files::directory(dir, true)?;
    let intent: Value =
        serde_json::from_slice(&files::read(&dir.join("intent.json"), 128_000)?)?;
    let receipt: Value =
        serde_json::from_slice(&files::read(&dir.join("status.json"), 65_536)?)?;
    if intent["id"].as_str() != dir.file_name().and_then(|v| v.to_str())
        || receipt["id"] != intent["id"]
        || receipt["requestHash"] != json_hash(&intent)?
    {
        return Err("operation_changed".into());
    }
    Ok((intent, receipt))
}

/// Only a completed, dump-free record may use the publisher's former package names.
/// These pins can prove what ran. They cannot construct a deployable Release.
fn recorded_package(version: product::Version, role: &str) -> Option<&str> {
    if version.build == product::STABLE && version.core < [2, 0, 0] {
        // 0.19.1 combined four images. 1.0 moved code checks to their own image.
        match role {
            "mira" | "mira-browser" | "daytona-check" if version.core < [0, 19, 1] => {
                return Some(role);
            }
            "daytona-check" if version.core < [1, 0, 0] => return Some("dashboard"),
            "daytona-check" => return Some("code-check"),
            _ => {}
        }
    }
    current_package(role)
}

fn settle(dir: &Path) -> Result<bool> {
    let (intent, receipt) = read_journal(dir)?;
    let backup = dir.join("database.dump");
    let has_backup = exists(&backup)?;
    if receipt["state"] == "failed" {
        return Ok(receipt["recovered"] == true
            && (receipt["migrationStarted"] == false
                || receipt["code"] == "operator_recovered")
            && !has_backup);
    }
    let recipe: Recipe = serde_json::from_value(intent["target"].clone())?;
    if !operation_id(intent["id"].as_str().ok_or("operation_invalid")?)
        || recipe.state_directory != dir.parent().ok_or("path_changed")?
    {
        return Err("operation_changed".into());
    }
    let rel = &intent["release"];
    if receipt["state"] != "succeeded"
        || receipt["phase"] != "complete"
        || receipt["migrationStarted"] != true
        || receipt["version"] != rel["version"]
        || receipt["revision"] != rel["revision"]
        || recipe.services.is_empty()
    {
        return Ok(false);
    }
    let repo = rel["repository"].as_str().ok_or("release_invalid")?;
    let pins = if has_backup {
        Release::new(rel, repo)?.images
    } else {
        manifest(rel, repo, recorded_package)?.1
    };
    if !recipe.services.iter().all(|s| {
        let c = &receipt["containers"][&s.name];
        c["running"] == true
            && c["health"] == "healthy"
            && c["image"]
                .as_str()
                .is_some_and(|v| pins.get(s.app.as_str()) == Some(&v))
    }) {
        return Ok(false);
    }
    if has_backup {
        files::private_file(&backup)?;
        fs::remove_file(backup)?;
        fs::File::open(dir)?.sync_all()?;
    }
    Ok(true)
}

pub(super) async fn preflight(
    hash: &str,
    release: &Value,
    expected: &Value,
) -> Result<()> {
    let mut seen = inspect(Request {
        target_hash: hash.to_owned(),
        release: release.clone(),
        allow_current: false,
        drained: true,
    })
    .await?;
    let mut previous = expected.clone();
    for value in [&mut seen, &mut previous] {
        for c in value["containers"]
            .as_object_mut()
            .ok_or("confirmation_changed")?
            .values_mut()
        {
            c.as_object_mut()
                .ok_or("confirmation_changed")?
                .remove("health");
        }
    }
    if previous != seen {
        return Err("confirmation_changed".into());
    }
    Ok(())
}
pub(super) fn save(
    dir: &Path,
    receipt: &mut Value,
    previous: Option<&[u8]>,
) -> Result<()> {
    receipt["updatedAt"] = (chrono::Utc::now().timestamp_millis() as f64 / 1000.).into();
    files::replace(
        &dir.join("status.json"),
        &serde_json::to_vec(receipt)?,
        previous,
    )
}

pub async fn submit(req: Submit) -> Result<Value> {
    let entry = authority(&req.target_hash)?;
    let recipe: Recipe = serde_json::from_value(entry.target.clone())?;
    let dir = location(&recipe, &req.id)?;
    let intent = json!({"id":req.id,"target":entry.target,"release":req.release,"expected":req.expected});
    let lookup = Lookup {
        id: req.id.clone(),
        target_hash: req.target_hash.clone(),
    };
    let existing = || -> Result<()> {
        let (original, _) = read_journal(&dir)?;
        if original != intent {
            return Err("operation_changed".into());
        }
        Ok(())
    };
    if exists(&dir)? {
        existing()?;
        return status(lookup).await;
    }
    files::directory(&recipe.directory, false)?;
    let lock = fs::File::open(&recipe.directory)?;
    lock.try_lock().map_err(|_| "operation_busy")?;
    if exists(&dir)? {
        existing()?;
        drop(lock);
        return status(lookup).await;
    }
    let now = chrono::Utc::now().timestamp();
    if !(now + 1..=now + 90).contains(&req.deadline) {
        return Err("request_expired".into());
    }
    preflight(&req.target_hash, &req.release, &req.expected).await?;
    let mut unresolved = 0;
    for entry in fs::read_dir(&recipe.state_directory)? {
        if !settle(&entry?.path()).unwrap_or(false) {
            unresolved += 1;
        }
        if unresolved >= 100 {
            return Err("history_limit".into());
        }
    }
    if chrono::Utc::now().timestamp() >= req.deadline {
        return Err("request_expired".into());
    }
    files::require_space(&fs::File::open(&recipe.state_directory)?, 0)?;
    let mut command = vec![
        "/usr/bin/systemd-run".into(),
        "--quiet".into(),
        "--collect".into(),
        "--service-type=exec".into(),
        format!("--unit=homelab-release-{}.service", req.id.replace('-', "")),
    ];
    for property in [
        "UMask=0077",
        "RuntimeMaxSec=1800",
        "TimeoutStopSec=15",
        "KillMode=control-group",
        "Restart=no",
        "StandardOutput=null",
        "StandardError=null",
    ] {
        command.push(format!("--property={property}"));
    }
    if let Some(env) = &recipe.environment_file {
        files::private_file(env)?;
        command.push(format!(
            "--property=EnvironmentFile={}",
            env.to_str().ok_or("path_changed")?
        ));
    }
    command.extend([
        "/usr/local/libexec/homelab-host".into(),
        "release-run".into(),
        req.target_hash.clone(),
        req.id.clone(),
    ]);
    private_dir(&dir)?;
    files::replace(
        &dir.join("intent.json"),
        &serde_json::to_vec(&intent)?,
        None,
    )?;
    let mut receipt = json!({"id":req.id,"requestHash":json_hash(&intent)?,"state":"running","phase":"accepted","changesStarted":false,"migrationStarted":false});
    save(&dir, &mut receipt, None)?;
    recipe.execute(&command, 10).await?;
    drop(lock);
    status(lookup).await
}

pub async fn run(hash: &str, id: &str) -> Result<()> {
    let entry = authority(hash)?;
    let recipe: Recipe = serde_json::from_value(entry.target.clone())?;
    let dir = location(&recipe, id)?;
    files::directory(&recipe.directory, false)?;
    let lock = fs::File::open(&recipe.directory)?;
    let started = tokio::time::Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => break,
            Err(std::fs::TryLockError::WouldBlock)
                if started.elapsed() < Duration::from_secs(15) =>
            {
                tokio::time::sleep(Duration::from_millis(100)).await
            }
            _ => return Err("operation_busy".into()),
        }
    }
    let (intent, receipt) = read_journal(&dir)?;
    if intent["target"] != entry.target
        || receipt["state"] != "running"
        || receipt["phase"] != "accepted"
        || receipt["changesStarted"] != false
        || receipt["migrationStarted"] != false
    {
        return Err("operation_replay".into());
    }
    let release = Release::new(&intent["release"], &entry.repository)?;
    let approval = &intent["expected"];
    let authorized = (&recipe, &entry.target);
    runner::install(&dir, authorized, hash, &release, approval, receipt).await?;
    settle(&dir)?;
    Ok(())
}

/// A worker may reconnect to a different process after self-update. The durable host
/// journal is authoritative even if the original SSH request never got a response.
pub async fn status(req: Lookup) -> Result<Value> {
    if !operation_id(&req.id) {
        return Err("operation_invalid".into());
    }
    let authority = authority(&req.target_hash)?;
    let target: Recipe = serde_json::from_value(authority.target.clone())?;
    files::directory(&target.state_directory, true)?;
    let dir = target.state_directory.join(&req.id);
    match std::fs::symlink_metadata(&dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(json!({"state":"absent","id":req.id}));
        }
        v => {
            v?;
        }
    }
    let (intent, mut receipt) = read_journal(&dir)?;
    if intent["target"] != authority.target {
        return Err("operation_changed".into());
    }
    let fields = receipt.as_object_mut().ok_or("operation_changed")?;
    fields.retain(|k, _| {
        matches!(
            k.as_str(),
            "id" | "requestHash"
                | "state"
                | "phase"
                | "updatedAt"
                | "changesStarted"
                | "migrationStarted"
                | "code"
                | "reason"
                | "recovered"
                | "version"
                | "revision"
                | "containers"
        )
    });
    if receipt["state"] == "running" {
        let name = format!("homelab-release-{}.service", req.id.replace('-', ""));
        let state = target
            .command(
                "/usr/bin/systemctl",
                &["show", &name, "--property=ActiveState", "--value"],
            )
            .await?;
        if !matches!(state.trim(), "active" | "activating" | "deactivating") {
            receipt["state"] = "unknown".into();
            receipt["code"] = "runner_interrupted".into();
        }
    }
    Ok(receipt)
}

/// A local operator independently restores data. A network client cannot clear a failed migration.
pub async fn recover(hash: &str, id: &str, database_restored: bool) -> Result<()> {
    let entry = authority(hash)?;
    let recipe: Recipe = serde_json::from_value(entry.target.clone())?;
    let dir = location(&recipe, id)?;
    files::directory(&recipe.directory, false)?;
    let lock = fs::File::open(&recipe.directory)?;
    lock.try_lock().map_err(|_| "operation_busy")?;
    let unit = format!("homelab-release-{}.service", id.replace('-', ""));
    let active = recipe
        .command(
            "/usr/bin/systemctl",
            &["show", &unit, "--property=ActiveState", "--value"],
        )
        .await?;
    if matches!(active.trim(), "active" | "activating" | "deactivating") {
        return Err("host_busy".into());
    }
    let (intent, mut receipt) = read_journal(&dir)?;
    if intent["target"] != entry.target
        || !matches!(
            receipt["state"].as_str(),
            Some("running" | "unknown" | "failed")
        )
    {
        return Err("recovery_invalid".into());
    }
    if receipt["migrationStarted"] == true && !database_restored {
        return Err("database_recovery_required".into());
    }
    let bytes = files::read(&dir.join("status.json"), 65_536)?;
    if serde_json::from_slice::<Value>(&bytes)? != receipt {
        return Err("operation_changed".into());
    }
    runner::verify_restoration(&recipe, &dir, &intent["expected"]).await?;
    receipt["state"] = "failed".into();
    receipt["phase"] = "failed".into();
    receipt["code"] = "operator_recovered".into();
    receipt["recovered"] = true.into();
    save(&dir, &mut receipt, Some(&bytes))
}
