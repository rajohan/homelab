use super::{config::Deployment, *};
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use sqlx::{PgConnection, Row};
use std::collections::HashMap;

struct Observed {
    container: String,
    service: Option<String>,
    time: DateTime<Utc>,
    public: Value,
}
struct Source {
    complete_containers: bool,
    time: DateTime<Utc>,
    rows: Vec<Observed>,
}
pub(super) async fn auth(
    db: &mut PgConnection,
    repo: &str,
    cfg: &Deployment,
) -> Result<Vec<Value>, Error> {
    let keys = cfg
        .sources
        .iter()
        .map(|s| format!("updates:{s}"))
        .collect::<Vec<_>>();
    let records=sqlx::query("SELECT key,value->>'capturedAt' AS captured,value->'complete'='true'::jsonb AS complete,
         value->'coveredKinds' ? 'container' AS containers, (SELECT coalesce(jsonb_agg(item ORDER BY ordinal),'[]'::jsonb)
         FROM jsonb_array_elements(value->'items') WITH ORDINALITY a(item,ordinal) WHERE starts_with(item->>'image',$2)) AS items
         FROM operation_snapshots WHERE key=ANY($1)").bind(keys).bind(format!("ghcr.io/{}/auth:",repo.to_lowercase())).fetch_all(&mut *db).await?;
    let now = Utc::now();
    let stale_before = now - Duration::hours(26);
    let latest = now + Duration::minutes(1);
    let mut sources = HashMap::<String, Source>::new();
    for row in records {
        let stamp: String = row.try_get("captured")?;
        let time = DateTime::parse_from_rfc3339(&stamp)
            .map_err(|_| http::failed())?
            .to_utc();
        let complete = time <= latest && row.try_get::<bool, _>("complete")?;
        let inventory: Value = row.try_get("items")?;
        let rows=inventory.as_array().into_iter().flatten().filter_map(|i|{
            let image=i["image"].as_str()?;
            let version=i["installedVersion"].as_str().or_else(||image.split_once(':')?.1.split('@').next()).unwrap_or("unknown");
            Some(Observed{container:i["id"].as_str()?.into(),service:None,time,public:json!({"name":i["name"],"version":version,"image":image,"capturedAt":stamp,"stale":!complete||time<stale_before})})
        }).collect();
        let key: &str = row.try_get("key")?;
        sources.insert(
            key.trim_start_matches("updates:").into(),
            Source {
                time,
                complete_containers: complete
                    && row
                        .try_get::<Option<bool>, _>("containers")?
                        .unwrap_or(false),
                rows,
            },
        );
    }
    for target in &cfg.targets {
        let Some(auth) = &target.auth else { continue };
        let Some(source) = cfg
            .connections
            .iter()
            .find(|c| c.id == auth.connection)
            .map(|c| &c.source)
        else {
            continue;
        };
        if !cfg.sources.contains(source) {
            continue;
        }
        let receipts:Vec<(Uuid,Value,Value)>=sqlx::query_as("SELECT id,plan,receipt FROM release_deployments WHERE target=$1 AND configuration=$2 AND receipt->'auth'->>'state'='succeeded' ORDER BY id DESC LIMIT 32").bind(&target.id).bind(target.revision(&cfg.connections)?).fetch_all(&mut *db).await?;
        for (id, plan, progress) in receipts {
            let receipt = &progress["auth"];
            let release = &plan["release"];
            let expected = &plan["authExpected"];
            if !evidence::plan(&plan)
                || !evidence::progress(&progress)
                || expected.is_null()
                || release["repository"] != repo
                || !evidence::complete(id, auth, release, expected, receipt)
            {
                continue;
            }
            let Some(time) = receipt["updatedAt"]
                .as_f64()
                .and_then(|v| DateTime::from_timestamp_millis((v * 1000.) as i64))
            else {
                continue;
            };
            if time > latest {
                continue;
            }
            let Some(image) = release["images"]
                .as_array()
                .and_then(|im| im.iter().find(|v| v["app"] == "auth"))
                .and_then(|v| v["reference"].as_str())
            else {
                continue;
            };
            if sources
                .get(source)
                .is_some_and(|s| s.complete_containers && s.time >= time)
            {
                continue;
            }
            let inventory = sources.entry(source.clone()).or_insert_with(|| Source {
                time,
                complete_containers: false,
                rows: vec![],
            });
            for s in &auth.services {
                let before = &expected["containers"][&s.name];
                let after = &receipt["containers"][&s.name];
                let service =
                    serde_json::to_string(&[&auth.connection, &auth.project, &s.name])?;
                let id = |c: &Value| c["id"].as_str().map(|id| format!("docker:{id}"));
                let old = id(before);
                let Some(new) = id(after) else { continue };
                let matches = |o: &Observed| {
                    o.service.as_ref() == Some(&service)
                        || o.container == new
                        || old.as_ref() == Some(&o.container)
                        || [before, after].iter().any(|c| {
                            c["name"].is_string() && c["name"] == o.public["name"]
                        })
                };
                if inventory
                    .rows
                    .iter()
                    .any(|o| matches(o) && o.time <= latest && o.time >= time)
                {
                    continue;
                }
                inventory.rows.retain(|o| !matches(o));
                inventory.rows.push(Observed{container:new,service:Some(service),time,public:json!({"name":s.name,"version":release["version"],"image":image,"capturedAt":time.to_rfc3339_opts(SecondsFormat::Millis,true),"stale":time<stale_before})});
            }
        }
    }
    Ok(cfg
        .sources
        .iter()
        .filter_map(|s| sources.remove(s))
        .flat_map(|s| s.rows.into_iter().map(|r| r.public))
        .collect())
}
