//! Only a saved operator profile takes precedence over the executor's API
//! account. Once saved, neither a pause nor a credential error can select
//! the old account again. No bearer is issued for a profile.
use crate::{
    Error,
    access::{self, Machine},
    mira,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, Row, types::Json};
use uuid::Uuid;

struct Saved {
    id: Uuid,
    generation: Uuid,
    version: i32,
    enabled: bool,
    capabilities: Vec<String>,
}

impl Saved {
    fn machine(self, owner: &str) -> Option<Machine> {
        self.enabled
            .then(|| Machine::profile(owner, self.id, self.generation, self.capabilities))
    }
}

async fn stored(db: &mut PgConnection, owner: &str) -> Result<Option<Saved>, Error> {
    let row = sqlx::query(
        "SELECT id,generation,version,enabled,capabilities
        FROM mira_dashboard_profiles WHERE owner=$1",
    )
    .bind(owner)
    .fetch_optional(db)
    .await?;
    let Some(row) = row else { return Ok(None) };
    Ok(Some(Saved {
        id: row.try_get("id")?,
        generation: row.try_get("generation")?,
        version: row.try_get("version")?,
        enabled: row.try_get("enabled")?,
        capabilities: row.try_get::<Json<Vec<String>>, _>("capabilities")?.0,
    }))
}

// No database failure, invalid generation, or disabled profile may fall back
// to the executor token.
pub(in crate::mira) async fn configured(pool: &PgPool, owner: &str) -> Option<Machine> {
    let saved = stored(&mut *pool.acquire().await.ok()?, owner).await.ok()?;
    if let Some(saved) = saved {
        return saved.machine(owner);
    }
    let token = std::env::var("HOMELAB_MIRA_DASHBOARD_TOKEN").ok()?;
    access::authenticate(pool, &format!("Bearer {token}"))
        .await
        .ok()
}

pub(in crate::mira) async fn current(
    db: &mut PgConnection,
    owner: &str,
    account: Uuid,
    credential: Uuid,
) -> Result<Option<Machine>, Error> {
    if let Some(saved) = stored(db, owner).await? {
        return Ok(saved
            .machine(owner)
            .filter(|m| m.id == account && m.credential == credential));
    }
    Ok(access::current(db, account, credential).await?)
}

// Serialize the first save as well as later edits with authorization of
// reviewed requests, even while no profile row exists.
async fn lock(db: &mut PgConnection, owner: &str) -> Result<(), Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('mira:profile:'||$1,0))")
        .bind(owner)
        .execute(db)
        .await?;
    Ok(())
}

pub(in crate::mira) async fn locked_profile(
    db: &mut PgConnection,
    owner: &str,
) -> Result<Option<Machine>, Error> {
    lock(db, owner).await?;
    Ok(stored(db, owner)
        .await?
        .and_then(|saved| saved.machine(owner)))
}

pub(in crate::mira) async fn locked(
    db: &mut PgConnection,
    owner: &str,
    account: Uuid,
    credential: Uuid,
) -> Result<Option<Machine>, Error> {
    lock(db, owner).await?;
    if let Some(saved) = stored(db, owner).await? {
        return Ok(saved
            .machine(owner)
            .filter(|m| m.id == account && m.credential == credential));
    }
    Ok(access::locked(db, account, credential).await?)
}

pub(in crate::mira) async fn exists(pool: &PgPool, owner: &str) -> Result<bool, Error> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM mira_dashboard_profiles WHERE owner=$1)",
    )
    .bind(owner)
    .fetch_one(pool)
    .await?)
}

#[derive(Deserialize)]
struct Binding {
    account: Uuid,
    credential: Uuid,
    subject: String,
}

async fn issuer(
    db: &mut PgConnection,
    owner: &str,
    worker: Option<Uuid>,
) -> Result<Option<Value>, Error> {
    Ok(sqlx::query_scalar(concat!(
        "SELECT j FROM mira_runtime_status r CROSS JOIN LATERAL jsonb_array_elements(r.integrations) j
        WHERE r.id=1 AND ",fresh_heartbeat!("r.heartbeat_at"),
        " AND ($2::uuid IS NULL OR r.worker_id=$2) AND j->>'key'='dashboard' AND j->>'owner'=$1"
    )).bind(owner).bind(worker).fetch_optional(db).await?)
}

async fn linked(
    db: &mut PgConnection,
    binding: &Value,
) -> Result<Option<Machine>, Error> {
    if binding.get("account").is_none() {
        return Ok(None);
    }
    let b: Binding = serde_json::from_value(binding.clone())?;
    Ok(access::current(db, b.account, b.credential)
        .await?
        .filter(|m| m.subject == b.subject))
}

pub(in crate::mira) async fn observed(
    pool: &PgPool,
    owner: &str,
    worker: Option<Uuid>,
) -> Result<Option<Machine>, Error> {
    let mut db = pool.acquire().await?;
    let Some(binding) = issuer(&mut db, owner, worker).await? else {
        return Ok(None);
    };
    if let Some(saved) = stored(&mut db, owner).await? {
        return Ok(saved.machine(owner));
    }
    linked(&mut db, &binding).await
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::mira) struct DashboardProfile {
    /// A new generation invalidates unspent authorizations from older versions.
    version: i32,
    ready: bool,
    enabled: bool,
    account: Option<String>,
    available: Vec<String>,
    capabilities: Vec<String>,
    revision: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(in crate::mira) struct EditDashboardProfile {
    revision: String,
    enabled: bool,
    capabilities: Vec<String>,
}

// These are permissions the Dashboard connection can actually use. Mail,
// knowledge, personal work and other integrations have their own controls.
fn available() -> Vec<String> {
    let all: Vec<_> = crate::automation::GRANTS.keys().cloned().collect();
    let sample = Machine::profile("", Uuid::nil(), Uuid::nil(), all.clone());
    let operations = crate::ops::dashboard_grants(|op| super::allows(&sample, op, true));
    all.into_iter()
        .filter(|key| {
            operations.contains(&key.as_str())
                || mira::record_delete::profile_only(key)
                || matches!(
                    key.as_str(),
                    "mira:conversations:read"
                        | "mira:agents:read"
                        | "infrastructure:refresh"
                        | "backups:refresh"
                        | "alerts:refresh"
                        | "operations:maintain"
                        | "applications:start"
                        | "applications:stop"
                        | "applications:restart"
                        | "updates:publish"
                        | "maintenance:restart"
                        | "backups:propose"
                )
        })
        .chain(mira::operator::permissions().map(str::to_owned))
        .collect()
}

async fn describe(db: &mut PgConnection, owner: &str) -> Result<DashboardProfile, Error> {
    let binding = issuer(db, owner, None).await?;
    let mut view = DashboardProfile {
        version: 0,
        ready: binding.is_some(),
        enabled: false,
        account: None,
        available: available(),
        capabilities: Vec::new(),
        revision: String::new(),
    };
    if let Some(saved) = stored(db, owner).await? {
        view.version = saved.version;
        view.enabled = saved.enabled;
        view.capabilities = saved.capabilities;
        view.revision = mira::turns::fingerprint(&(owner, saved.generation))?;
    } else {
        if let Some(binding) = binding.as_ref()
            && let Some(machine) = linked(db, binding).await?
        {
            view.account =
                sqlx::query_scalar("SELECT label FROM automation_accounts WHERE id=$1")
                    .bind(machine.id)
                    .fetch_optional(&mut *db)
                    .await?;
            view.enabled = true;
            view.capabilities = view
                .available
                .iter()
                .filter(|name| {
                    !mira::record_delete::profile_only(name)
                        && !mira::operator::permissions().any(|key| key == name.as_str())
                        && machine.has_grant(name)
                })
                .cloned()
                .collect();
        }
        view.revision = mira::turns::fingerprint(&(
            owner,
            binding,
            &view.capabilities,
            view.enabled,
        ))?;
    }
    Ok(view)
}

pub(in crate::mira) async fn read(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    let _: crate::Empty = serde_json::from_value(input)?;
    Ok(json!(describe(&mut *pool.acquire().await?, owner).await?))
}

pub(in crate::mira) async fn save(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    let edit: EditDashboardProfile = serde_json::from_value(input)?;
    if edit.revision.len() != 64 {
        return Err(Error::bad("Invalid dashboard profile."));
    }
    let mut tx = pool.begin().await?;
    mira::lock_controls(&mut tx, owner).await?;
    lock(&mut tx, owner).await?;
    let existing = describe(&mut tx, owner).await?;
    if edit.revision != existing.revision {
        return Err(Error::conflict(
            "Dashboard access changed. Reopen the editor.",
        ));
    }
    if !existing.ready && (edit.enabled || existing.version == 0) {
        return Err(Error::precondition(
            "Connect the Mira executor before enabling dashboard access.",
        ));
    }
    if edit.capabilities.len() > existing.available.len() {
        return Err(Error::bad("Too many dashboard permissions."));
    }
    let capabilities: Vec<_> = existing
        .available
        .into_iter()
        .filter(|g| edit.capabilities.contains(g))
        .collect();
    if capabilities.len() != edit.capabilities.len()
        || edit.enabled && capabilities.is_empty()
    {
        return Err(Error::bad("Choose valid, distinct dashboard permissions."));
    }
    let id=sqlx::query_scalar::<_,Uuid>(
        "INSERT INTO mira_dashboard_profiles(owner,id,generation,version,enabled,capabilities)
         VALUES($1,$2,$3,1,$4,$5)
         ON CONFLICT(owner) DO UPDATE SET generation=excluded.generation,
             version=mira_dashboard_profiles.version+1,enabled=excluded.enabled,
             capabilities=excluded.capabilities,updated_at=clock_timestamp()
         RETURNING id"
    ).bind(owner).bind(Uuid::now_v7()).bind(Uuid::new_v4()).bind(edit.enabled)
        .bind(Json(capabilities)).fetch_one(&mut *tx).await?;
    let action = if edit.enabled {
        "control.dashboard_profile_saved"
    } else {
        "control.dashboard_profile_paused"
    };
    crate::event(&mut tx, owner, action, &id.to_string()).await?;
    let result = describe(&mut tx, owner).await?;
    tx.commit().await?;
    Ok(json!(result))
}
