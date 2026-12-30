use super::*;
use std::{fs, io, path::PathBuf};

const ROOT: &str = "/var/lib/homelab-dashboard/maintenance-v1";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lookup {
    id: Uuid,
}
fn location(id: Uuid) -> Result<PathBuf> {
    if id.is_nil() {
        return Err("invalid_operation".into());
    }
    Ok(Path::new(ROOT).join(id.to_string()))
}
fn private_dir(path: &Path) -> Result<bool> {
    let builder = fs::DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = builder;
        builder.mode(0o700);
        builder
    };
    let made = match builder.create(path) {
        Ok(()) => {
            fs::File::open(path.parent().ok_or("missing_parent")?)?.sync_all()?;
            true
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => false,
        Err(e) => return Err(e.into()),
    };
    files::directory(path, true)?;
    Ok(made)
}
fn read(dir: &Path) -> Result<(Intent, Value, Vec<u8>)> {
    files::directory(dir, true)?;
    let intent: Intent =
        serde_json::from_slice(&files::read(&dir.join("request.json"), 128_000)?)?;
    let bytes = files::read(&dir.join("receipt.json"), 65_536)?;
    let receipt: Value = serde_json::from_slice(&bytes)?;
    if location(intent.id)? != dir
        || receipt["id"] != intent.id.to_string()
        || receipt["requestHash"] != hash(&intent)?
    {
        return Err("maintenance_receipt_changed".into());
    }
    Ok((intent, receipt, bytes))
}
fn hash(intent: &Intent) -> Result<String> {
    crate::digest::json_hash(&serde_json::to_value(intent)?)
}
fn store(dir: &Path, receipt: &Value, prior: Option<&[u8]>) -> Result<()> {
    files::replace(
        &dir.join("receipt.json"),
        &serde_json::to_vec(receipt)?,
        prior,
    )
}
fn public(mut receipt: Value) -> Value {
    if let Some(o) = receipt.as_object_mut() {
        o.remove("guests");
        o.remove("busOperator");
        o.remove("busProof");
    }
    receipt
}
pub async fn submit(intent: Intent) -> Result<Value> {
    let dir = location(intent.id)?;
    let root = Path::new(ROOT);
    files::trusted_ancestors(root)?;
    let authority = intent.resolve()?;
    private_dir(root)?;
    let root_lock = fs::File::open(root)?;
    root_lock.try_lock().map_err(|_| "controller_busy")?;
    if dir.try_exists()? {
        let (_, r, _) = read(&dir)?;
        if r["requestHash"] != hash(&intent)? {
            return Err("confirmation_changed".into());
        }
        return Ok(public(r));
    }
    let now = chrono::Utc::now().timestamp();
    if !(now + 1..=now + 360).contains(&intent.expires) {
        return Err("confirmation_expired".into());
    }
    if !private_dir(&dir)? {
        return Err("controller_busy".into());
    }
    files::replace(
        &dir.join("request.json"),
        &serde_json::to_vec(&intent)?,
        None,
    )?;
    let mut r = json!({"id":intent.id,"requestHash":hash(&intent)?,"state":"accepted"});
    if authority.system_bus()
        || intent.idle_only == Some(true)
            && intent
                .unit
                .as_deref()
                .is_some_and(homelab_versions::targets::main_bus_unit)
    {
        r["busOperator"] = bus::login_uid()?.into();
    }
    store(&dir, &r, None)?;
    // The detached process inspects the durable receipt under the node lock before changing anything.
    drop(root_lock);
    command::run(
        "/usr/bin/systemd-run",
        [
            "--quiet",
            "--collect",
            "--service-type=exec",
            "--property=UMask=0077",
            "--property=Restart=no",
            "--property=RuntimeMaxSec=610",
            &format!("--unit=homelab-restart-{}.service", intent.id),
            "/usr/local/libexec/homelab-host",
            "maintenance-run",
            &intent.id.to_string(),
        ],
    )
    .await?;
    Ok(public(r))
}
pub async fn run(raw: &str) -> Result<()> {
    let id = Uuid::parse_str(raw)?;
    let dir = location(id)?;
    let root = Path::new(ROOT);
    files::trusted_ancestors(root)?;
    files::directory(root, true)?;
    files::directory(&dir, true)?;
    let operation = fs::File::open(&dir)?;
    operation.try_lock().map_err(|_| "operation_busy")?;
    let (intent, mut r, bytes) = read(&dir)?;
    if r["state"] != "accepted" {
        return Ok(());
    }
    let operator = r["busOperator"]
        .as_u64()
        .and_then(|n| u32::try_from(n).ok());
    let prepared = async {
        let node_lock = fs::File::open(root)?;
        node_lock.try_lock().map_err(|_| "controller_busy")?;
        let a = intent.resolve()?;
        intent.check_deadline()?;
        let guests = a.prepare(&intent, operator).await?;
        let backup = if a.unit.as_deref() == Some(physical::SCHEDULER) {
            let Some(guard) = physical::backup_guard().await? else {
                return Ok(None);
            };
            if a.location.identity(a.unit.as_deref()).await? != intent.expected() {
                return Err("maintenance_identity_changed".into());
            }
            Some(guard)
        } else {
            None
        };
        intent.check_deadline()?;
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(Some((
            node_lock, a, guests, backup,
        )))
    }
    .await;
    let (_node, approved, guests, _backup) = match prepared {
        Ok(Some(ready)) => ready,
        declined => {
            r["state"] = "refused".into();
            match declined {
                Ok(None) => r["reason"] = "proxmox-backup".into(),
                Err(e)
                    if intent.idle_only == Some(true)
                        && intent.unit.as_deref() == Some("dbus.service")
                        && matches!(
                            e.to_string().as_str(),
                            "clients"
                                | "sessions"
                                | "workloads"
                                | "inhibitors"
                                | "network"
                        ) =>
                {
                    r["reason"] = "bus-client-busy".into();
                }
                _ => {}
            }
            return store(&dir, &r, Some(&bytes));
        }
    };
    if intent.idle_only == Some(true) {
        if let Err(reason) = idle::check(&approved, &intent, operator).await {
            r["state"] = "refused".into();
            r["reason"] = reason.into();
            return store(&dir, &r, Some(&bytes));
        }
        if approved
            .location
            .identity(approved.unit.as_deref())
            .await
            .ok()
            != Some(intent.expected())
            || intent.check_deadline().is_err()
        {
            r["state"] = "refused".into();
            return store(&dir, &r, Some(&bytes));
        }
    }
    r["state"] = "verifying".into();
    r["guests"] = guests;
    store(&dir, &r, Some(&bytes))?;
    // Loss of the dispatch response is normal when SSH, the VM, or its host restarts.
    // Only a later measured identity, matching workloads, and passing health can settle this.
    let prior = serde_json::to_vec(&r)?;
    // Sync and the final bus or guest identity checks can outlive the approval.
    match approved.dispatch(&r["guests"], &intent).await {
        Err(e) if e.to_string() == "confirmation_expired" => {
            r["state"] = "refused".into();
            store(&dir, &r, Some(&prior))?;
        }
        Ok(()) if approved.system_bus() => {
            r["busProof"] = serde_json::to_value(bus::proof().await?)?;
            store(&dir, &r, Some(&prior))?;
        }
        _ => {}
    }
    Ok(())
}
async fn verify(intent: &Intent, r: &Value) -> Result<Identity> {
    let authority = intent.resolve()?;
    let confirmed = authority.system_bus() && !r["busProof"].is_null();
    if confirmed && serde_json::to_value(bus::proof().await?)? != r["busProof"] {
        return Err("system_bus_changed".into());
    }
    authority.recovered(intent, &r["guests"], confirmed).await
}
pub async fn status(query: Lookup) -> Result<Value> {
    let dir = location(query.id)?;
    let root = Path::new(ROOT);
    files::trusted_ancestors(root)?;
    if !root.try_exists()? {
        return Ok(json!({"state":"missing","id":query.id}));
    }
    files::directory(root, true)?;
    if !dir.try_exists()? {
        return Ok(json!({"state":"missing","id":query.id}));
    }
    let (intent, mut r, prior) = read(&dir)?;
    if r["state"] == "verified" && !r["busProof"].is_null() {
        if verify(&intent, &r).await.is_err() {
            r["state"] = "unverified".into();
        }
        return Ok(public(r));
    }
    if !matches!(r["state"].as_str(), Some("accepted" | "verifying")) {
        return Ok(public(r));
    }
    if r["state"] == "accepted" && chrono::Utc::now().timestamp() < intent.expires {
        return Ok(public(r));
    }
    let lock = fs::File::open(&dir)?;
    match lock.try_lock() {
        Err(std::fs::TryLockError::WouldBlock) => return Ok(public(r)),
        Err(e) => return Err(e.into()),
        Ok(()) => (),
    }
    // Another reader or the detached runner may have settled it before we acquired the lock.
    let (_, current, bytes) = read(&dir)?;
    if bytes != prior {
        return Ok(public(current));
    }
    if r["state"] == "accepted" {
        if chrono::Utc::now().timestamp() >= intent.expires {
            r["state"] = "refused".into();
            store(&dir, &r, Some(&prior))?;
        }
    } else if let Ok(identity) = verify(&intent, &r).await {
        if r["busOperator"].is_number() && r["busProof"].is_null() {
            r["busProof"] = serde_json::to_value(bus::proof().await?)?;
        }
        r["state"] = "verified".into();
        r["identity"] = serde_json::to_value(identity)?;
        store(&dir, &r, Some(&prior))?;
    }
    Ok(public(r))
}
