use super::{
    evidence::{Bus, Observation},
    plans::{self, Entry},
    recipe::{self, Kind},
};
use crate::{
    Error,
    ops::{
        audit, lock_queue, object, registry, sha256,
        updates::{config, regex},
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use std::collections::BTreeMap;
use uuid::Uuid;

const CHANGED: &str = "Restart status changed. Refresh and confirm again.";
const BATCH_CHANGED: &str =
    "The required services changed. Review the current list before restarting.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Request {
    target: String,
    revision: String,
    request_id: Uuid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Confirmation {
    target: String,
    revision: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Batch {
    request_id: Uuid,
    targets: Vec<Confirmation>,
}

fn validate(target: &str, revision: &str) -> Result<(), Error> {
    if !regex!(r"^[a-z][a-z0-9-]{0,63}$").is_match(target)
        || !crate::ops::updates::is_hex_64(revision)
    {
        return Err(Error::bad("Invalid restart confirmation."));
    }
    Ok(())
}
pub(in crate::ops) fn schema(op: &str) -> Value {
    let id = json!({"type":"string","format":"uuid"});
    let target = json!({"type":"string","pattern":"^[a-z][a-z0-9-]{0,63}$"});
    let revision = json!({"type":"string","pattern":"^[a-f0-9]{64}$"});
    if op == "ops_maintenance_request" {
        object(
            json!({"requestId":id,"target":target,"revision":revision}),
            &["requestId", "target", "revision"],
        )
    } else {
        let item = object(
            json!({"target":target,"revision":revision}),
            &["target", "revision"],
        );
        object(
            json!({"requestId":id,"targets":{"type":"array","minItems":1,"maxItems":8192,"items":item}}),
            &["requestId", "targets"],
        )
    }
}

pub(in crate::ops) async fn control(
    pool: &PgPool,
    actor: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    if crate::is_external()
        || !crate::has_grant("maintenance:restart")
        || !crate::has_grant("jobs:run")
    {
        return Err(Error::forbidden(
            "A recently verified human operator must confirm restarts.",
        ));
    }
    let mut tx = pool.begin().await?;
    lock_queue(&mut tx).await?;
    let id = if op == "ops_maintenance_request" {
        request(&mut tx, actor, serde_json::from_value(input)?, false).await?
    } else {
        batch(&mut tx, actor, serde_json::from_value(input)?).await?
    };
    tx.commit().await?;
    Ok(crate::ops::responses::id(id))
}

/// Admit a service restart approved in Chat through the same revision and queue locks as Restarts.
pub(crate) async fn reviewed_service(
    tx: &mut Transaction<'_, Postgres>,
    actor: &str,
    request_id: Uuid,
    target: String,
    revision: String,
) -> Result<(Uuid, bool), Error> {
    if crate::is_external()
        || !crate::has_grant("maintenance:restart")
        || !crate::has_grant("jobs:run")
    {
        return Err(Error::forbidden(
            "A verified operator must confirm the service restart.",
        ));
    }
    lock_queue(tx).await?;
    let active=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM job_runs WHERE state IN ('queued','running') AND starts_with(action,'maintenance.')
        AND payload->>'target'=$1 AND payload->>'revision'=$2 AND idempotency_key<>$3)
        OR EXISTS(SELECT FROM operation_snapshots s JOIN operation_snapshots a ON a.key='maintenance.proxmox.active'
        AND s.key='maintenance.proxmox.run:'||(a.value->>'id') WHERE s.value->>'target'=$1 AND s.value->>'revision'=$2 AND s.value->>'id'<>$4)")
        .bind(&target).bind(&revision).bind(format!("{actor}:maintenance:{request_id}")).bind(request_id.to_string()).fetch_one(&mut **tx).await?;
    if active {
        return Err(Error::conflict(
            "A restart for this service revision is already in progress.",
        ));
    }
    let id = request(
        tx,
        actor,
        Request {
            target,
            revision,
            request_id,
        },
        true,
    )
    .await?;
    let controller = sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT FROM operation_snapshots WHERE key=$1 AND value->>'actor'=$2)")
        .bind(format!("maintenance.proxmox.run:{id}")).bind(actor).fetch_one(&mut **tx).await?;
    Ok((id, controller))
}

async fn request(
    tx: &mut Transaction<'_, Postgres>,
    actor: &str,
    input: Request,
    service_only: bool,
) -> Result<Uuid, Error> {
    validate(&input.target, &input.revision)?;
    let key = format!("{actor}:maintenance:{}", input.request_id);
    let earlier=sqlx::query_as::<_,(Uuid,String,String,String)>(
        "SELECT id,requested_by,payload->>'target',payload->>'revision' FROM job_runs WHERE idempotency_key=$1
         UNION ALL SELECT (value->>'id')::uuid,value->>'actor',value->>'target',value->>'revision'
         FROM operation_snapshots WHERE key='maintenance.proxmox.run:'||$2 LIMIT 1"
    ).bind(&key).bind(input.request_id.to_string()).fetch_optional(&mut **tx).await?;
    if let Some((id, owner, target, revision)) = earlier {
        if actor != owner || input.target != target || input.revision != revision {
            return Err(Error::conflict(
                "This request ID belongs to another restart.",
            ));
        }
        return Ok(id);
    }
    let connections = config::load()?.targets;
    let recipes = recipe::load(&connections)?;
    let entry = plans::fleet(tx, &recipes, &connections)
        .await?
        .into_iter()
        .find(|r| {
            r.target.id == input.target
                && (!service_only || r.target.kind == Kind::Service)
                && r.plan.allowed
                && r.plan.revision == input.revision
        })
        .ok_or_else(|| Error::conflict(CHANGED))?;
    let required_only = entry.plan.discovered;
    dispatch(tx, actor, input.request_id, &entry, required_only, None).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Payload<'a> {
    target: &'a str,
    configuration: &'a str,
    revision: &'a str,
    expected: &'a Observation,
    #[serde(skip_serializing_if = "Option::is_none")]
    unit: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    required_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    receiver_version: Option<&'a str>,
}

pub(super) async fn dispatch(
    tx: &mut Transaction<'_, Postgres>,
    actor: &str,
    id: Uuid,
    entry: &Entry,
    required_only: bool,
    receiver_version: Option<&str>,
) -> Result<Uuid, Error> {
    let plan = &entry.plan;
    let r = &entry.target;
    if actor == "system:updates" {
        if entry.plan.discovered {
            let receiver = receiver_version.is_some()
                && r.worker_independent
                && r.proxmox.is_none()
                && r.service.as_deref().is_some_and(|unit| {
                    homelab_versions::targets::monitor_receiver(
                        &plan.inspect_target,
                        &r.connection,
                        unit,
                    )
                });
            if !required_only
                || !(receiver || matches!(entry.main_recovery, Some(Bus::Qualified)))
            {
                return Err(Error::precondition(
                    "A discovered service needs an operator-confirmed restart.",
                ));
            }
        } else {
            r.follow_up()?;
        }
    }
    let state = entry
        .observation
        .as_ref()
        .filter(|_| plan.allowed)
        .ok_or_else(|| Error::conflict(CHANGED))?;
    if required_only && (r.kind != Kind::Service || plan.required != Some(true)) {
        return Err(Error::conflict(
            "The restart requirement or service identity changed. Refresh the list.",
        ));
    }
    if r.proxmox.is_some() || r.physical_node == Some(true) {
        if sqlx::query_scalar::<_,bool>(
            "SELECT EXISTS(SELECT FROM release_deployments WHERE finished_at IS NULL)
             OR EXISTS(SELECT FROM operation_snapshots WHERE key='maintenance.proxmox.active')"
        ).fetch_one(&mut **tx).await? {
            return Err(Error::conflict("Another maintenance operation is already in progress."));
        }
        let mut record = json!({"id":id,"actor":actor,"target":r.id,"label":r.label,"revision":plan.revision,
            "configuration":entry.configuration,"expected":state,"requiredOnly":required_only,"phase":"waiting"});
        if plan.discovered {
            record["reportedHost"] = json!(plan.inspect_target);
            record["unit"] = json!(r.service);
        }
        sqlx::query("INSERT INTO operation_snapshots(key,value,captured_at)
            VALUES('maintenance.proxmox.active',$1,now()),('maintenance.proxmox.run:'||$2,
            $3::jsonb||jsonb_build_object('started',floor(extract(epoch FROM clock_timestamp()))::bigint),now())")
            .bind(json!({"id":id})).bind(id.to_string()).bind(record).execute(&mut **tx).await?;
        audit(tx, actor, "maintenance.proxmox.requested", &r.id).await?;
        return Ok(id);
    }
    let action = entry.job_action();
    let (job, raw) = registry::definition(tx, &action).await?;
    let payload = Payload {
        target: &r.id,
        configuration: &entry.configuration,
        revision: &plan.revision,
        expected: state,
        required_only: required_only.then_some(true),
        receiver_version,
        unit: if plan.discovered {
            r.service.as_deref()
        } else {
            None
        },
    };
    registry::enqueue_integration(
        tx,
        &job,
        &raw,
        actor,
        &format!("{actor}:maintenance:{id}"),
        &payload,
        &format!("Restart {}", r.label),
    )
    .await
}

async fn batch(
    tx: &mut Transaction<'_, Postgres>,
    actor: &str,
    input: Batch,
) -> Result<Uuid, Error> {
    if input.targets.is_empty() || input.targets.len() > 8192 {
        return Err(Error::bad("Select at least one service."));
    }
    let mut reviewed = BTreeMap::new();
    for item in &input.targets {
        validate(&item.target, &item.revision)?;
        if reviewed
            .insert(item.target.as_str(), item.revision.as_str())
            .is_some()
        {
            return Err(Error::conflict(BATCH_CHANGED));
        }
    }
    let hash = sha256(&serde_json::to_vec(&reviewed.iter().collect::<Vec<_>>())?);
    let id = input.request_id;
    let key = format!("maintenance.batch:{id}");
    if let Some(previous) = sqlx::query_scalar::<_, Value>(
        "SELECT value FROM operation_snapshots WHERE key=$1",
    )
    .bind(&key)
    .fetch_optional(&mut **tx)
    .await?
    {
        if previous["actor"] != actor || previous["requestHash"] != hash {
            return Err(Error::conflict(
                "The request ID belongs to a different operation.",
            ));
        }
        return Ok(id);
    }
    let connections = config::load()?.targets;
    let recipes = recipe::load(&connections)?;
    let entries = plans::fleet(tx, &recipes, &connections).await?;
    let mut steps = Vec::new();
    for e in entries.iter().filter(|e| {
        e.target.kind == Kind::Service && e.plan.allowed && e.plan.required == Some(true)
    }) {
        let r = &e.target;
        let state = e
            .observation
            .as_ref()
            .filter(|s| s.invocation_id.is_some())
            .ok_or_else(|| Error::conflict(BATCH_CHANGED))?;
        if reviewed.get(r.id.as_str()).copied() != Some(e.plan.revision.as_str()) {
            return Err(Error::conflict(BATCH_CHANGED));
        }
        let connection = connections
            .iter()
            .find(|c| c.id == r.connection)
            .ok_or_else(|| Error::conflict(BATCH_CHANGED))?;
        let unit = state
            .canonical_unit
            .as_deref()
            .or(r.service.as_deref())
            .ok_or_else(|| Error::conflict(BATCH_CHANGED))?;
        steps.push(json!({"target":r.id,"configuration":e.configuration,"host":connection.address(),"port":connection.port,"hostLabel":e.plan.host.label,
            "unit":unit,"label":r.label,"bootId":state.boot_id,"invocationId":state.invocation_id,"state":"waiting","checkedAfter":0}));
    }
    if steps.len() != reviewed.len() {
        return Err(Error::conflict(BATCH_CHANGED));
    }
    if sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM operation_snapshots WHERE starts_with(key,'maintenance.batch:') AND value->>'phase' IN ('waiting','running') AND NOT(value ? 'parent'))")
        .fetch_one(&mut **tx).await? {return Err(Error::conflict("A confirmed restart batch is already in progress."));}
    let snapshot = json!({"id":id,"actor":actor,"requested":chrono::Utc::now().timestamp_millis(),"phase":"waiting","requestHash":hash,"steps":steps});
    sqlx::query("INSERT INTO operation_snapshots(key,value,captured_at) VALUES($1,$2,clock_timestamp())")
        .bind(key).bind(snapshot).execute(&mut **tx).await?;
    audit(tx, actor, "maintenance.batch_requested", &id.to_string()).await?;
    Ok(id)
}
