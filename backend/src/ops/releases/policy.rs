use super::{config::Deployment, *};
use chrono::{DateTime, Duration, Utc};
use serde::Serialize;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Window {
    start: String,
    minutes: u16,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    target: String,
    revision: String,
    version: i32,
    mode: String,
    window: Window,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pause {
    target: String,
    version: i32,
    paused: bool,
    reason: Option<String>,
    until: Option<i64>,
}

pub(super) fn schema(op: &str) -> Value {
    let target = json!({"type":"string","pattern":"^[a-z][a-z0-9-]{0,49}$"});
    let version = json!({"type":"integer","minimum":0});
    if op == "ops_releases_deployment_policy" {
        object(
            json!({"target":target,"revision":{"type":"string","pattern":"^[a-f0-9]{64}$"},"version":version,"mode":{"enum":["manual","patch","minor"]},"window":object(json!({"start":{"type":"string","pattern":"^(?:[01][0-9]|2[0-3]):[0-5][0-9]$"},"minutes":{"type":"integer","minimum":15,"maximum":240}}),&["start","minutes"])}),
            &["target", "revision", "version", "mode", "window"],
        )
    } else {
        object(
            json!({"target":target,"version":version,"paused":{"type":"boolean"},"reason":{"type":["string","null"],"maxLength":1000},"until":{"type":["integer","null"],"minimum":1}}),
            &["target", "version", "paused", "reason", "until"],
        )
    }
}
fn zone() -> Result<String, Error> {
    let name = std::env::var("TZ")
        .ok()
        .or_else(|| iana_time_zone::get_timezone().ok())
        .ok_or_else(|| {
            Error::precondition("Choose an IANA time zone for the deployment window.")
        })?;
    name.parse::<chrono_tz::Tz>().map_err(|_| {
        Error::precondition("Choose an IANA time zone for the deployment window.")
    })?;
    Ok(name)
}
// The database version only changes on writes. The recipe, its connection
// and the server clock can change independently between review and save.
fn policy_revision(configuration: &str, zone: &str) -> String {
    evidence::digest(&json!([configuration, zone]))
}

pub(super) async fn summary(
    db: &mut sqlx::PgConnection,
    target: &str,
    configuration: &str,
) -> Result<Value, Error> {
    let zone = zone()?;
    let row:Option<Value>=sqlx::query_scalar(r#"SELECT jsonb_build_object('target',target,'version',version,'mode',mode,'window',"window",'timeZone',$3::text,'paused',active,'reason',CASE WHEN active THEN disable_reason END,'until',CASE WHEN active THEN floor(extract(epoch FROM disabled_until)*1000)::bigint END,'configurationChanged',configuration<>$2 OR time_zone<>$3) FROM (SELECT *,paused AND (disabled_until IS NULL OR disabled_until>clock_timestamp()) AS active FROM release_deployment_policies WHERE target=$1) p"#)
      .bind(target).bind(configuration).bind(&zone).fetch_optional(db).await?;
    let mut policy = row.unwrap_or_else(|| {
        json!({
            "target": target, "version": 0, "mode": "manual",
            "window": {"start": "03:00", "minutes": 60}, "timeZone": zone,
            "paused": false, "reason": null, "until": null, "configurationChanged": false
        })
    });
    policy["revision"] = policy_revision(configuration, &zone).into();
    Ok(policy)
}
pub(super) fn window_end(policy: &Value, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let time = policy["window"]["start"].as_str()?;
    let minutes = policy["window"]["minutes"]
        .as_i64()
        .filter(|v| (15..=240).contains(v))?;
    let zone = policy["timeZone"].as_str()?.parse::<chrono_tz::Tz>().ok()?;
    let daily = schedules::Schedule::Daily { time: time.into() };
    let mut cursor = now - Duration::hours(27);
    let mut latest = None;
    for _ in 0..5 {
        let next = daily.next_in(cursor, cursor, zone).ok()?;
        if next > now {
            break;
        }
        if next.with_timezone(&zone).format("%H:%M").to_string() == time {
            latest = Some(next);
        }
        cursor = next;
    }
    latest
        .map(|start| start + Duration::minutes(minutes))
        .filter(|end| *end > now)
}
pub(super) async fn allowed(
    db: &mut sqlx::PgConnection,
    target: &str,
    configuration: &str,
    version: i32,
    end: DateTime<Utc>,
) -> Result<bool, Error> {
    let p = summary(db, target, configuration).await?;
    let now: DateTime<Utc> = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(db)
        .await?;
    Ok(p["version"] == version
        && p["mode"] != "manual"
        && p["paused"] == false
        && p["configurationChanged"] == false
        && window_end(&p, now) == Some(end))
}

pub(super) async fn change(
    pool: &PgPool,
    actor: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let config = Deployment::load()?;
    let mut tx = pool.begin().await?;
    lock_queue(&mut tx).await?;
    let (id, verb, count) = if op == "ops_releases_deployment_policy" {
        let p: Policy = serde_json::from_value(input)?;
        if p.version < 0
            || !matches!(p.mode.as_str(), "manual" | "patch" | "minor")
            || !(15..=240).contains(&p.window.minutes)
            || !updates::regex!(r"^(?:[01][0-9]|2[0-3]):[0-5][0-9]\z")
                .is_match(&p.window.start)
        {
            return Err(Error::bad(
                "Choose a valid deployment mode and daily maintenance window.",
            ));
        }
        let revision = config.target(&p.target)?.revision(&config.connections)?;
        let zone = zone()?;
        if p.revision != policy_revision(&revision, &zone) {
            return Err(Error::conflict(
                "The deployment configuration changed. Reopen the policy before saving.",
            ));
        }
        let count = if p.version == 0 {
            sqlx::query(r#"INSERT INTO release_deployment_policies(target,configuration,mode,"window",time_zone,updated_by) VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT DO NOTHING"#)
                .bind(&p.target).bind(revision).bind(p.mode).bind(json!(p.window)).bind(zone).bind(actor).execute(&mut *tx).await?.rows_affected()
        } else {
            sqlx::query(r#"UPDATE release_deployment_policies SET version=version+1,configuration=$2,mode=$3,"window"=$4,time_zone=$5,updated_by=$6,updated_at=now() WHERE target=$1 AND version=$7"#)
                .bind(&p.target).bind(revision).bind(p.mode).bind(json!(p.window)).bind(zone).bind(actor).bind(p.version).execute(&mut *tx).await?.rows_affected()
        };
        (p.target, "releases.policy_changed", count)
    } else {
        if input.get("until").is_none() || input.get("reason").is_none() {
            return Err(Error::bad("Supply the pause reason and deadline."));
        }
        let p: Pause = serde_json::from_value(input)?;
        config.target(&p.target)?;
        let reason = p.reason.as_deref().map(str::trim);
        if p.version < 0
            || (p.paused != reason.is_some())
            || (!p.paused && p.until.is_some())
            || reason.is_some_and(|r| {
                r.is_empty()
                    || r.encode_utf16().count() > 1000
                    || r.chars().any(char::is_control)
            })
        {
            return Err(Error::bad("Choose a valid pause reason."));
        }
        let deadline = p
            .until
            .map(|s| {
                DateTime::from_timestamp_millis(s)
                    .filter(|d| *d > Utc::now())
                    .ok_or_else(|| {
                        Error::bad("Choose a future time to resume deployment.")
                    })
            })
            .transpose()?;
        let count=sqlx::query("UPDATE release_deployment_policies SET version=version+1,paused=$3,disable_reason=$4,disabled_until=$5,updated_by=$6,updated_at=now() WHERE target=$1 AND version=$2").bind(&p.target).bind(p.version).bind(p.paused).bind(reason).bind(deadline).bind(actor).execute(&mut *tx).await?.rows_affected();
        (
            p.target,
            if p.paused {
                "releases.policy_paused"
            } else {
                "releases.policy_resumed"
            },
            count,
        )
    };
    if count != 1 {
        return Err(Error::conflict(
            "The deployment policy changed. Refresh and try again.",
        ));
    }
    audit(&mut tx, actor, verb, &id).await?;
    tx.commit().await?;
    Ok(crate::ops::responses::ok())
}
