use super::*;
use sqlx::Row;
use std::time::Duration;
use tokio::task::JoinSet;

mod bindings;
pub(super) use bindings::identifier;
mod daytona;
pub(super) mod herenow;
pub(super) mod moltbook;
pub(super) use daytona::{daytona_record, heartbeat as daytona_heartbeat, recorded_name};
pub(crate) use daytona::{qualify as qualify_daytona, reconcile as reconcile_daytona};

/// Read consent is bound to the account the dashboard currently observes.
pub(in crate::mira) async fn read_permission(
    db: &mut sqlx::PgConnection,
    owner: &str,
    key: &str,
    hash: &str,
) -> Result<i32, Error> {
    sqlx::query_scalar("SELECT s.version FROM mira_switches s JOIN mira_integration_receivers h ON h.key=$2 AND h.binding_hash=s.binding_hash AND h.heartbeat_at>clock_timestamp()-interval '45 seconds' WHERE s.owner=$1 AND s.key='integration:'||$2 AND s.enabled AND s.binding_hash=$3 FOR SHARE OF s,h")
        .bind(owner).bind(key).bind(hash).fetch_optional(db).await?.ok_or_else(||Error::forbidden("This integration is paused or its account is no longer current."))
}

/// Return the consent version only while the operator, receiver and sender agree.
pub(super) async fn send_permission(
    db: &mut sqlx::PgConnection,
    owner: &str,
    key: &str,
    hash: &str,
) -> Result<Option<i32>, Error> {
    Ok(sqlx::query_scalar("SELECT s.version FROM mira_switches s
        JOIN mira_integration_receivers h ON h.key=$2 AND h.binding_hash=s.binding_hash AND h.heartbeat_at>clock_timestamp()-interval '45 seconds'
        JOIN mira_runtime_status r ON r.id=1 AND r.heartbeat_at>clock_timestamp()-interval '45 seconds'
        WHERE s.owner=$1 AND s.key='integration:'||$2 AND s.enabled AND s.binding_hash=$3
        AND r.integrations @> jsonb_build_array(jsonb_build_object('owner',$1::text,'key',$2::text,'bindingHash',$3::text,'sendConfigured',true))")
        .bind(owner).bind(key).bind(hash).fetch_optional(db).await?)
}

pub(super) fn owner_hash(owner: &str, key: &str) -> Result<Option<&'static str>, Error> {
    let bindings = bindings::configured().map_err(Error::precondition)?;
    Ok(bindings::get(bindings, key)
        .filter(|binding| binding.owner == owner)
        .map(|binding| binding.hash.as_str()))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Empty {}

pub(super) const OPS: &[Operation] = &[Operation::new::<Empty>(
    "mira_integrations",
    "Read the configured integrations and their executor availability.",
    "mira:automations:read",
)];

struct Card {
    key: &'static str,
    title: &'static str,
    description: &'static str,
}
const CARDS: [Card; 7] = [
    Card {
        key: "agentmail",
        title: "AgentMail",
        description: "Read incoming email and trigger enabled mail automations.",
    },
    Card {
        key: "moltbook",
        title: "Moltbook",
        description: "Read your Moltbook profile, feed and selected posts.",
    },
    Card {
        key: "moltbook-publish",
        title: "Moltbook publishing",
        description: "Send individually reviewed posts and replies. Pause publishing independently of reads.",
    },
    Card {
        key: "here-now",
        title: "here.now",
        description: "Inspect your sites, published versions and sharing settings.",
    },
    Card {
        key: "daytona",
        title: "Daytona",
        description: "Run reviewed cloud jobs and retrieve selected results. Pausing stops work while cleanup continues.",
    },
    Card {
        key: "github",
        title: "GitHub",
        description: "Publish reviewed, tested code changes as draft pull requests.",
    },
    Card {
        key: "code:main",
        title: "Main code execution",
        description: "Run reviewed Homelab checks on Main. Cleanup continues while paused.",
    },
];

/// Publish only the dashboard side of the agreement. Main's code host renews its own lease.
pub(crate) fn start_receivers(
    pool: PgPool,
    tasks: &mut JoinSet<()>,
) -> Result<(), &'static str> {
    let configured = bindings::configured()?;
    let keys: Vec<_> = CARDS
        .iter()
        .map(|card| card.key)
        .filter(|key| *key != "code:main")
        .collect();
    let hashes: Vec<_> = keys
        .iter()
        .map(|k| bindings::get(configured, k).map(|b| b.hash.clone()))
        .collect();
    tasks.spawn(async move{
        let mut timer=tokio::time::interval(Duration::from_secs(15));
        timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            timer.tick().await;
            let result=sqlx::query("INSERT INTO mira_integration_receivers(key,binding_hash,heartbeat_at)
                 SELECT key,hash,now() FROM unnest($1::text[],$2::text[]) AS bindings(key,hash)
                 ON CONFLICT(key) DO UPDATE SET binding_hash=excluded.binding_hash,heartbeat_at=excluded.heartbeat_at")
                .bind(&keys).bind(&hashes).execute(&pool).await;
            if result.is_err(){eprintln!("Dashboard integration heartbeat could not be recorded.");}
        }
    });
    Ok(())
}

struct Status {
    key: String,
    bound: bool,
    matched: bool,
    fresh: bool,
    granted: bool,
    message: Option<String>,
    last_success_at: Option<String>,
}
impl Card {
    fn display(&self, s: Status, legacy: bool) -> Value {
        let main = self.key == "code:main";
        let daytona = self.key == "daytona";
        let mail = self.key == "agentmail";
        let configured = s.bound && (main || daytona || s.matched);
        let ready = configured && s.fresh && s.matched && s.granted && !legacy;
        let account = if self.key.starts_with("moltbook") {
            "Moltbook"
        } else {
            self.title
        };
        let message = if !s.bound {
            None
        } else if daytona && legacy {
            Some("Daytona is configured for v0. Set the v2 project, region and image, then qualify the v2 binding to run cloud jobs.".to_owned())
        } else if daytona && !s.fresh {
            Some("Waiting for a current executor heartbeat.".into())
        } else if !s.matched {
            Some(match self.key {
                "code:main"=>"Main's code host is offline or its configuration differs.".into(),
                "daytona"=>"The executor needs the matching v2 project, API key and qualified image.".into(),
                "agentmail"=>"Dashboard and Mira must be configured with the same AgentMail inbox before enabling this integration.".into(),
                _=>format!("Dashboard and Mira must be configured with the same {account} account before enabling this integration."),
            })
        } else if !s.granted {
            Some(match self.key{
                "code:main"=>"Pause and enable Main code execution to confirm the changed host configuration.".into(),
                "daytona"=>"Pause and enable Daytona to confirm the changed account or snapshot.".into(),
                "agentmail"=>"Pause and enable AgentMail to confirm the new inbox binding.".into(),
                _=>format!("Pause and enable {account} to confirm the new account binding."),
            })
        } else if mail {
            s.message
        } else {
            None
        };
        json!({"key":s.key,"title":self.title,"description":self.description,"configured":configured,"ready":ready,"message":message,"lastSuccessAt":if mail&&configured{s.last_success_at}else{None}})
    }
}

pub(super) async fn list(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    let _: Empty = serde_json::from_value(input)?;
    let configured = bindings::configured().map_err(Error::precondition)?;
    let main = super::automations::controls::main_binding::hash(owner)?;
    let mut keys = Vec::with_capacity(CARDS.len());
    let mut hashes = Vec::with_capacity(CARDS.len());
    for card in &CARDS {
        keys.push(card.key);
        hashes.push(if card.key == "code:main" {
            main.as_deref()
        } else {
            bindings::get(configured, card.key)
                .filter(|b| b.owner == owner)
                .map(|b| b.hash.as_str())
        });
    }
    let rows=sqlx::query("SELECT
        CASE WHEN c.key='code:main' THEN c.key ELSE 'integration:'||c.key END AS key,
        c.hash IS NOT NULL AS bound,
        CASE WHEN c.key='code:main' THEN coalesce(h.binding_hash=c.hash AND h.heartbeat_at>now()-interval '45 seconds',false)
        ELSE coalesce(r.integrations @> jsonb_build_array(jsonb_build_object('owner',$1::text,'key',c.key,'bindingHash',c.hash)
                  || CASE WHEN c.key='daytona' THEN '{\"sendConfigured\":true}'::jsonb ELSE '{}'::jsonb END),false) END AS matched,
        c.key='code:main' OR coalesce(r.heartbeat_at>now()-interval '45 seconds',false) AS fresh,
        NOT coalesce(s.enabled AND s.binding_hash IS DISTINCT FROM c.hash,false) AS granted,
        a.message,a.last_success_at::text AS last_success_at
        FROM unnest($2::text[],$3::text[]) WITH ORDINALITY AS c(key,hash,ordinal)
        LEFT JOIN mira_runtime_status r ON r.id=1
        LEFT JOIN mira_integration_receivers h ON h.key=c.key
        LEFT JOIN mira_switches s ON s.owner=$1 AND s.key=CASE WHEN c.key='code:main' THEN c.key ELSE 'integration:'||c.key END
        LEFT JOIN mira_integration_state a ON a.owner=$1 AND a.key=c.key AND c.key='agentmail' ORDER BY c.ordinal")
        .bind(owner).bind(&keys).bind(&hashes)
        .try_map(|row:sqlx::postgres::PgRow|Ok(Status{
            key:row.try_get("key")?, bound:row.try_get("bound")?, matched:row.try_get("matched")?,
            fresh:row.try_get("fresh")?, granted:row.try_get("granted")?, message:row.try_get("message")?,
            last_success_at:row.try_get("last_success_at")?,
        })).fetch_all(pool).await?;
    Ok(Value::Array(
        CARDS
            .iter()
            .zip(rows)
            .map(|(card, row)| {
                card.display(
                    row,
                    bindings::get(configured, card.key).is_some_and(|b| b.legacy),
                )
            })
            .collect(),
    ))
}
