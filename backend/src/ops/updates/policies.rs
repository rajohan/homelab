use super::config::{Config, Driver, Target};
use crate::{
    Error,
    ops::{audit, object},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Row, Transaction};
use std::collections::HashMap;

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Category {
    Software,
    Toolchains,
}
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct Policy {
    pub target: String,
    host: String,
    revision: String,
    category: Category,
    label: String,
    source: String,
    pub enabled: bool,
    pub version: i32,
    pub(super) configuration_changed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub allow_digest: Option<bool>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Write {
    target: String,
    revision: String,
    enabled: bool,
    version: i32,
    allow_digest: Option<bool>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Expected {
    target: String,
    version: i32,
    revision: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Group {
    host: Value,
    enabled: bool,
    expected: Vec<Expected>,
}
pub(super) async fn read<'c>(
    db: impl sqlx::Executor<'c, Database = Postgres>,
    targets: &[Target],
) -> Result<Vec<Policy>, Error> {
    let settings = sqlx::query(
        "SELECT target,enabled,version,configuration,allow_digest FROM update_policies",
    )
    .fetch_all(db)
    .await?;
    let mut rows = Vec::new();
    for t in targets.iter().filter(|t| t.policy()) {
        let record = settings.iter().find(|s| s.get::<&str, _>("target") == t.id);
        let revision = t.revision();
        let changed =
            record.is_some_and(|r| r.get::<&str, _>("configuration") != revision);
        let enabled = record.is_some_and(|r| r.get::<bool, _>("enabled")) && !changed;
        let runtime =
            matches!(&t.driver, Driver::Native{item,..} if item.starts_with("runtime:"));
        rows.push(Policy {
            target: t.id.clone(),
            host: t.host_key(),
            revision,
            category: if runtime {
                Category::Toolchains
            } else {
                Category::Software
            },
            label: t.label.clone(),
            source: t.source.clone(),
            enabled,
            version: record.map_or(0, |r| r.get("version")),
            configuration_changed: changed,
            allow_digest: t.digest_policy().then(|| {
                enabled && record.is_some_and(|r| r.get::<bool, _>("allow_digest"))
            }),
        });
    }
    Ok(rows)
}
async fn save(
    tx: &mut Transaction<'_, Postgres>,
    target: &Target,
    who: &str,
    input: &Write,
) -> Result<(), Error> {
    if input.version < 0 {
        return Err(Error::bad("Invalid policy version."));
    }
    if input.allow_digest == Some(true) && (!input.enabled || !target.digest_policy()) {
        return Err(Error::bad(
            "Digest-only updates require an enabled Docker service tracking latest.",
        ));
    }
    let revision = target.revision();
    if input.revision != revision {
        return Err(Error::conflict(
            "The update configuration changed. Refresh and review it again.",
        ));
    }
    let added = if input.version == 0 {
        sqlx::query("INSERT INTO update_policies(target,enabled,version,configuration,allow_digest) VALUES($1,$2,1,$3,$4) ON CONFLICT(target) DO NOTHING").bind(&target.id).bind(input.enabled).bind(&revision).bind(input.allow_digest.unwrap_or(false)).execute(&mut **tx).await?.rows_affected()
    } else {
        0
    };
    if added == 0 {
        let updated=sqlx::query("UPDATE update_policies SET enabled=$2,version=version+1,configuration=$3,allow_digest=$2 AND coalesce($4::boolean,enabled AND configuration=$3 AND allow_digest) WHERE target=$1 AND version=$5").bind(&target.id).bind(input.enabled).bind(revision).bind(input.allow_digest).bind(input.version).execute(&mut **tx).await?.rows_affected();
        if updated != 1 {
            return Err(Error::conflict(
                "The automatic update policy changed. Refresh and try again.",
            ));
        }
    }
    let action = match input.allow_digest {
        Some(true) => "updates.digest_enabled",
        Some(false) => "updates.digest_disabled",
        None if input.enabled => "updates.automatic_enabled",
        None => "updates.automatic_disabled",
    };
    audit(tx, who, action, &target.id).await
}
pub(super) async fn write(
    pool: &PgPool,
    conf: &Config,
    actor: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    if !actor.starts_with("human:") {
        return Err(Error::forbidden(
            "A recently verified operator is required.",
        ));
    }
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('dashboard-update-policies'))")
        .execute(&mut *tx)
        .await?;
    let result = if op == "ops_updates_policy" {
        let req: Write = serde_json::from_value(input)?;
        let t = conf
            .targets
            .iter()
            .find(|t| t.policy() && t.id == req.target)
            .ok_or_else(|| {
                Error::missing(
                    "The automatic update target is no longer configured or installed.",
                )
            })?;
        save(&mut tx, t, actor, &req).await?;
        json!(crate::ops::responses::PolicyChange { updated: true })
    } else {
        let req: Group = serde_json::from_value(input)?;
        if !req.host.is_null()
            && !req
                .host
                .as_str()
                .is_some_and(|s| super::regex!(r"^host:[a-f0-9]{64}$").is_match(s))
            || !(1..=100).contains(&req.expected.len())
        {
            return Err(Error::bad("Invalid update policy group."));
        }
        let policies = read(&mut *tx, &conf.targets)
            .await?
            .into_iter()
            .filter(|p| req.host.is_null() || req.host == p.host)
            .collect::<Vec<_>>();
        let expected: HashMap<_, _> =
            req.expected.iter().map(|e| (&e.target, e)).collect();
        if policies.is_empty()
            || policies.len() != req.expected.len()
            || expected.len() != policies.len()
            || policies.iter().any(|p| {
                expected
                    .get(&p.target)
                    .is_none_or(|e| e.revision != p.revision || e.version != p.version)
            })
        {
            return Err(Error::conflict(
                "The update targets or policies changed. Refresh and review them again.",
            ));
        }
        let mut n = 0u32;
        for p in policies
            .into_iter()
            .filter(|p| p.configuration_changed || p.enabled != req.enabled)
        {
            let t = conf
                .targets
                .iter()
                .find(|t| t.id == p.target)
                .expect("validated policy target");
            save(
                &mut tx,
                t,
                actor,
                &Write {
                    target: p.target,
                    revision: p.revision,
                    enabled: req.enabled,
                    version: p.version,
                    allow_digest: None,
                },
            )
            .await?;
            n += 1;
        }
        json!(crate::ops::responses::PolicyChange { updated: n })
    };
    tx.commit().await?;
    Ok(result)
}
pub(super) fn schema(op: &str) -> Value {
    let target = json!({"type":"string","minLength":1,"maxLength":64});
    let revision = json!({"type":"string","pattern":"^[a-f0-9]{64}$"});
    let version = json!({"type":"integer","minimum":0});
    if op == "ops_updates_policy" {
        object(
            json!({"target":target,"revision":revision,"enabled":{"type":"boolean"},"version":version,"allowDigest":{"type":"boolean"}}),
            &["target", "revision", "version", "enabled"],
        )
    } else {
        object(
            json!({"host":{"type":["null","string"],"pattern":"^host:[a-f0-9]{64}$"},"enabled":{"type":"boolean"},"expected":{"type":"array","minItems":1,"maxItems":100,"items":object(json!({"target":target,"version":version,"revision":revision}),&["target","version","revision"])}}),
            &["host", "enabled", "expected"],
        )
    }
}
