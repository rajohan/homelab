use super::*;
use serde::Deserialize;
use uuid::Uuid;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Peer {
    previous_id: String,
    container_id: String,
    installed: String,
    name: String,
    image: String,
}
struct Move<'a> {
    previous: &'a str,
    current: &'a str,
    name: &'a str,
    image: &'a str,
    installed: &'a str,
}

fn hex(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
fn move_id(
    rows: &mut [Value],
    m: Move<'_>,
    new_image: Option<&Value>,
) -> Result<(), Error> {
    // A daily inventory can lag several recreations. The host established the
    // current owner, name, literal image and platform digest before changing it.
    let mut matching = rows
        .iter()
        .enumerate()
        .filter(|(_, i)| i["kind"] == "container" && i["name"] == m.name);
    let Some((index, old)) = matching.next() else {
        return Ok(());
    };
    if matching.next().is_some() {
        return Err(changed());
    }
    if old["installed"] != m.installed || old["image"] != m.image {
        return Ok(());
    }
    let new_id = format!("docker:{}", m.current);
    if rows
        .iter()
        .enumerate()
        .any(|(i, s)| i != index && s["id"] == new_id)
    {
        return Err(changed());
    }
    let row = &mut rows[index];
    if !row["id"]
        .as_str()
        .and_then(|s| s.strip_prefix("docker:"))
        .is_some_and(hex)
        || !hex(m.previous)
        || !hex(m.current)
    {
        return Err(changed());
    }
    row["id"] = new_id.into();
    if let Some(item) = new_image {
        let still_candidate =
            row["available"] == item["available"] || row["available"].is_null();
        row["installed"] = item["available"].clone();
        row["image"] = item["availableImage"].clone();
        row["pinned"] = true.into();
        if !item["availableVersion"].is_null() {
            row["installedVersion"] = item["availableVersion"].clone();
        }
        if still_candidate {
            row["available"] = item["available"].clone();
            row["availableImage"] = item["availableImage"].clone();
            row["status"] = "current".into();
        }
    }
    Ok(())
}

pub(super) async fn record(
    tx: &mut Tx<'_>,
    claim: &Claim,
    target: &Target,
    item: &Value,
    receipt: &Value,
    observed: DateTime<Utc>,
) -> Result<(), Error> {
    let conf = config::load()?;
    if !conf
        .targets
        .iter()
        .any(|t| t.id == target.id && t.revision() == target.revision())
    {
        return Err(changed());
    }
    let locks = scope(target, &conf)?;
    let covered = sqlx::query_scalar::<_, bool>(
        "SELECT resource_keys @> $2 FROM job_runs WHERE id=$1",
    )
    .bind(claim.id)
    .bind(&locks)
    .fetch_one(&mut **tx)
    .await?;
    if !covered {
        return Err(changed());
    }
    let previous = receipt["previousId"]
        .as_str()
        .filter(|s| hex(s))
        .ok_or_else(changed)?;
    let current = receipt["containerId"]
        .as_str()
        .filter(|s| hex(s))
        .ok_or_else(changed)?;
    let moves: Vec<Peer> =
        serde_json::from_value(receipt["recreatedContainers"].clone())?;
    let mut names = BTreeSet::from([item["name"].as_str().ok_or_else(changed)?]);
    let mut old_ids = BTreeSet::from([previous]);
    let mut new_ids = BTreeSet::from([current]);
    if moves.len() > 30
        || moves.iter().any(|p| {
            !hex(&p.previous_id)
                || !hex(&p.container_id)
                || !p.installed.strip_prefix("sha256:").is_some_and(hex)
                || p.image.is_empty()
                || !names.insert(&p.name)
                || !old_ids.insert(&p.previous_id)
                || !new_ids.insert(&p.container_id)
        })
    {
        return Err(changed());
    }
    for source in sources(target, &conf)? {
        for (prefix, resolved) in [("updates", false), ("updates.resolved", true)] {
            let key = format!("{prefix}:{source}");
            let row=sqlx::query_as::<_,(Value,String)>("SELECT value,captured_at::text FROM operation_snapshots WHERE key=$1 FOR UPDATE").bind(&key).fetch_optional(&mut **tx).await?;
            let Some((before, checked)) = row else {
                continue;
            };
            let mut after = before.clone();
            let rows = after["items"].as_array_mut().ok_or_else(changed)?;
            for p in &moves {
                move_id(
                    rows,
                    Move {
                        previous: &p.previous_id,
                        current: &p.container_id,
                        name: &p.name,
                        image: &p.image,
                        installed: &p.installed,
                    },
                    None,
                )?;
            }
            move_id(
                rows,
                Move {
                    previous,
                    current,
                    name: item["name"].as_str().ok_or_else(changed)?,
                    image: item["image"].as_str().ok_or_else(changed)?,
                    installed: item["installed"].as_str().ok_or_else(changed)?,
                },
                Some(item),
            )?;
            if before == after {
                continue;
            }
            if resolved {
                remap(tx, claim.id, &source, &before, &after, &checked, &conf).await?;
            }
            if source == target.source {
                after["rebootRequired"] =
                    if target.sole_endpoint_for_source(&conf.targets) {
                        receipt["rebootRequired"].clone()
                    } else {
                        Value::Null
                    };
                after["rebootObservedAt"] =
                    observed.to_rfc3339_opts(SecondsFormat::Millis, true).into();
            }
            sqlx::query("UPDATE operation_snapshots SET value=$2,captured_at=greatest(captured_at,$3) WHERE key=$1")
                .bind(key)
                .bind(after)
                .bind(observed)
                .execute(&mut **tx)
                .await?;
        }
    }
    Ok(())
}

/// A provider can recreate a dependent in a different, queued part of the same
/// confirmation. Move approval only if the container ID is the sole changed field.
async fn remap(
    tx: &mut Tx<'_>,
    id: Uuid,
    source: &str,
    before: &Value,
    after: &Value,
    checked: &str,
    conf: &Config,
) -> Result<(), Error> {
    let peers=sqlx::query_as::<_,(Uuid,Value)>("SELECT p.id,p.payload FROM job_runs own JOIN job_runs p ON p.id<>own.id WHERE own.id=$1 AND starts_with(own.action,'updates.batch.') AND starts_with(p.action,'updates.batch.') AND p.state='queued' AND p.payload->>'source'=$2 AND p.requested_by=own.requested_by AND p.payload->>'requestId'=own.payload->>'requestId' AND p.payload->>'revision'=own.payload->>'revision' AND (p.payload->>'scope') IS NOT DISTINCT FROM (own.payload->>'scope') AND p.resource_keys && ARRAY(SELECT k FROM unnest(own.resource_keys) AS k WHERE starts_with(k,'host:')) ORDER BY p.id FOR UPDATE OF p").bind(id).bind(source).fetch_all(&mut **tx).await?;
    if peers.is_empty() {
        return Ok(());
    }
    let mut orig = before.clone();
    orig["checkedAt"] = checked.into();
    let mut latest = after.clone();
    latest["checkedAt"] = checked.into();
    for (id, mut payload) in peers {
        let mut touched = false;
        for entry in payload["items"].as_array_mut().ok_or_else(changed)? {
            let Some(t) = conf.targets.iter().find(|t| {
                t.id == entry["target"]
                    && t.source == source
                    && matches!(t.driver, Driver::Docker { .. })
            }) else {
                continue;
            };
            let Some((i, old)) = before["items"]
                .as_array()
                .ok_or_else(changed)?
                .iter()
                .enumerate()
                .find(|(_, r)| r["id"] == entry["item"])
            else {
                continue;
            };
            let new = &after["items"][i];
            if old["id"] == new["id"] {
                continue;
            }
            let mut identity_only = old.clone();
            identity_only["id"] = new["id"].clone();
            if identity_only != *new {
                continue;
            }
            let previous = selection::control(t, &orig, old);
            let next = selection::control(t, &latest, new);
            if previous["allowed"] == true
                && previous["revision"] == entry["revision"]
                && next["allowed"] == true
            {
                entry["item"] = new["id"].clone();
                entry["revision"] = next["revision"].clone();
                touched = true;
            }
        }
        if touched {
            sqlx::query("UPDATE job_runs SET payload=$2 WHERE id=$1")
                .bind(id)
                .bind(payload)
                .execute(&mut **tx)
                .await?;
        }
    }
    Ok(())
}
