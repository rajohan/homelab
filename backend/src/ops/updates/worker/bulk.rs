use super::*;
use crate::ops::updates::install::{ENTRY_BUDGET, MAX_PER_HOST, OVERHEAD, batch_key};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Batch {
    source: String,
    scope: Option<String>,
    request_id: Uuid,
    revision: String,
    selection: Option<String>,
    items: Vec<Entry>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    target: String,
    item: String,
    revision: String,
}

pub(super) fn register(
    entries: &mut Registry,
    conf: &Config,
    plans: &RestartPlans<'_>,
) -> Result<(), Error> {
    for source in &conf.sources {
        let owned = conf
            .targets
            .iter()
            .filter(|t| t.source == source.id)
            .collect::<Vec<_>>();
        if owned.is_empty() {
            continue;
        }
        let mut keys = BTreeSet::new();
        for t in owned {
            keys.extend(scope(t, conf, plans)?);
        }
        Definition{key:batch_key(&source.id),label:"Update host software".into(),
            description:"Install confirmed updates in order; stop this host on failure without rebooting or rolling back application data.".into(),
            resource_class:"interactive".into(),capability:"updates:apply".into(),resource_keys:keys.into_iter().collect(),
            timeout_ms:MAX_PER_HOST as i32*ENTRY_BUDGET+OVERHEAD,attempt_limit:1,retry_safe:false,interval_seconds:None,admission:Some("integration".into())}.register(entries)?;
    }
    Ok(())
}

/// Work on a successful sibling extends consent only for the time the shared host
/// was occupied. Failed or cancelled siblings stop this confirmation on that host.
async fn authorized(
    tx: &mut Tx<'_>,
    claim: &Claim,
    required: &[String],
) -> Result<(), Error> {
    let row:Option<(bool,bool,bool)>=sqlx::query_as(r#"WITH own AS (SELECT * FROM job_runs WHERE id=$1),
        related AS (SELECT peer.*,greatest(peer.started_at,own.created_at) AS credit_start,
        least(peer.finished_at,peer.started_at+peer.timeout_ms*interval '1 millisecond',now()) AS credit_end
        FROM own JOIN job_runs peer ON peer.id<>own.id AND starts_with(peer.action,'updates.batch.')
        AND peer.requested_by=own.requested_by AND peer.payload->>'requestId'=own.payload->>'requestId'
        AND peer.payload->>'revision'=own.payload->>'revision'
        AND (peer.payload->>'scope') IS NOT DISTINCT FROM (own.payload->>'scope')
        AND peer.resource_keys && ARRAY(SELECT k FROM unnest(own.resource_keys) k WHERE starts_with(k,'host:'))),
        successful AS (SELECT range_agg(tstzrange(credit_start,credit_end,'[)')) AS spans FROM related
        WHERE state='succeeded' AND started_at IS NOT NULL AND finished_at<=now() AND credit_end>credit_start)
        SELECT own.created_at>=now()-interval '1 hour'-coalesce((SELECT sum(upper(s)-lower(s)) FROM successful,unnest(spans) s),interval '0 seconds'),
        NOT EXISTS(SELECT FROM related WHERE state IN ('failed','timed_out','cancelled')),own.resource_keys @> $2 FROM own"#)
        .bind(claim.id).bind(required).fetch_optional(&mut **tx).await?;
    if row != Some((true, true, true)) {
        return Err(changed());
    }
    Ok(())
}

pub(in crate::ops) async fn run(
    pool: &PgPool,
    claim: &Claim,
) -> Result<Completion, Error> {
    let batch: Batch = serde_json::from_value(claim.payload.clone())?;
    use crate::ops::updates::is_hex_64;
    if claim.action != batch_key(&batch.source)
        || batch.items.is_empty()
        || batch.items.len() > MAX_PER_HOST
        || batch.request_id.is_nil()
        || !is_hex_64(&batch.revision)
        || batch.selection.as_deref().is_some_and(|s| !is_hex_64(s))
        || batch.scope.as_ref().is_some_and(|s| s != &batch.source)
    {
        return Err(changed());
    }
    let config = config::load()?;
    let plans = RestartPlans::load(&config.targets)?;
    let mut seen = BTreeSet::new();
    let mut selected = Vec::new();
    let mut keys = BTreeSet::new();
    for entry in &batch.items {
        let target = config
            .targets
            .iter()
            .find(|t| t.source == batch.source && t.id == entry.target)
            .ok_or_else(changed)?;
        if !is_hex_64(&entry.revision) || !seen.insert(&entry.item) {
            return Err(changed());
        }
        keys.extend(scope(target, &config, &plans)?);
        selected.push((
            target,
            Input {
                target: entry.target.clone(),
                item: entry.item.clone(),
                revision: entry.revision.clone(),
                automatic: false,
                install_latest: None,
                policy_version: None,
            },
        ));
    }
    // Recreate selected consumers first so a provider restart cannot invalidate
    // the identity that a later entry in this same confirmation approved.
    let mut pending = selected;
    let mut selected = Vec::with_capacity(pending.len());
    while !pending.is_empty() {
        let index=pending.iter().position(|(target,_)|{
            let Driver::Docker{project, namespace_dependents:Some(dependents),..}=&target.driver else{return true;};
            !pending.iter().any(|(other,_)|other.same_endpoint(target)&&matches!(&other.driver, Driver::Docker{project:peer,service,..} if peer==project&&dependents.contains(service)))
        }).ok_or_else(changed)?;
        selected.push(pending.remove(index));
    }
    let keys = keys.into_iter().collect::<Vec<_>>();
    let mut tx = claim.queue_transaction(pool).await?;
    authorized(&mut tx, claim, &keys).await?;
    tx.commit().await?;
    let total = selected.len();
    for (index, (target, input)) in selected.iter().enumerate() {
        let prefix = format!("{}/{} · ", index + 1, total);
        let result = apply(pool, claim, target, &keys, input, &prefix, &config).await;
        if !matches!(result, Ok(Completion::Succeeded)) {
            claim
                .progress(
                    pool,
                    &format!(
                        "{prefix}Failed. {} remaining updates were not started.",
                        total - index - 1
                    ),
                )
                .await?;
            return result;
        }
    }
    let unit = if total == 1 { "version" } else { "versions" };
    claim.summary(&format!("Verified {total} installed {unit}."))?;
    Ok(Completion::Succeeded)
}
