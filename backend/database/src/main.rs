use serde::Deserialize;
use sqlx::{Connection, PgConnection};
use std::{collections::BTreeMap, env, error::Error};
type Result<T> = std::result::Result<T, Box<dyn Error>>;
const FINGERPRINT: &str = include_str!("../../sql/schema-fingerprint.sql");
const SIGNATURES: &str = include_str!("../../sql/baseline/signatures.json");

/// One schema change. Applying it to a database at `revision - 1` produces `revision`.
struct Migration {
    component: &'static str,
    revision: i32,
    sql: &'static str,
}

/// Every migration, in order per component. To change a schema, add the next numbered file
/// under `backend/sql/migrations/<component>/`, list it here, and raise `revision` in
/// `signatures.json`. A migration at or below the component's `baseline` revision only
/// applies to an older database, because the baseline file already contains it.
const MIGRATIONS: &[Migration] = &[
    Migration {
        component: "dashboard",
        revision: 2,
        sql: include_str!("../../sql/migrations/dashboard/0002-retire-daytona.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 3,
        sql: include_str!("../../sql/migrations/dashboard/0003-retention-indexes.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 4,
        sql: include_str!(
            "../../sql/migrations/dashboard/0004-memory-general-task-authors.sql"
        ),
    },
    Migration {
        component: "dashboard",
        revision: 5,
        sql: include_str!("../../sql/migrations/dashboard/0005-memory-search.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 6,
        sql: include_str!("../../sql/migrations/dashboard/0006-run-usage.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 7,
        sql: include_str!("../../sql/migrations/dashboard/0007-agents.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 8,
        sql: include_str!(
            "../../sql/migrations/dashboard/0008-delegated-conversations.sql"
        ),
    },
    Migration {
        component: "dashboard",
        revision: 9,
        sql: include_str!("../../sql/migrations/dashboard/0009-conversation-summary.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 10,
        sql: include_str!("../../sql/migrations/dashboard/0010-default-model.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 11,
        sql: include_str!("../../sql/migrations/dashboard/0011-memory-review-preset.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 12,
        sql: include_str!("../../sql/migrations/dashboard/0012-agent-changes.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 13,
        sql: include_str!("../../sql/migrations/dashboard/0013-agent-code.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 14,
        sql: include_str!("../../sql/migrations/dashboard/0014-agent-turns.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 15,
        sql: include_str!("../../sql/migrations/dashboard/0015-addressees.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 16,
        sql: include_str!("../../sql/migrations/dashboard/0016-channels.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 17,
        sql: include_str!("../../sql/migrations/dashboard/0017-job-counts.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 18,
        sql: include_str!("../../sql/migrations/dashboard/0018-provider-connections.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 19,
        sql: include_str!("../../sql/migrations/dashboard/0019-sidebar.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 20,
        sql: include_str!("../../sql/migrations/dashboard/0020-delegated-work.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 21,
        sql: include_str!("../../sql/migrations/dashboard/0021-reply-suggestions.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 22,
        sql: include_str!("../../sql/migrations/dashboard/0022-message-reactions.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 23,
        sql: include_str!("../../sql/migrations/dashboard/0023-read-markers.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 24,
        sql: include_str!("../../sql/migrations/dashboard/0024-fallback-models.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 25,
        sql: include_str!("../../sql/migrations/dashboard/0025-retired-schedules.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 26,
        sql: include_str!("../../sql/migrations/dashboard/0026-browser-sessions.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 27,
        sql: include_str!(
            "../../sql/migrations/dashboard/0027-browser-file-requests.sql"
        ),
    },
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Signature {
    /// The revision this release requires.
    revision: i32,
    /// The revision the baseline file creates and a legacy conversion ends at.
    baseline: i32,
    /// Fingerprints of the revisions before the baseline.
    #[serde(default)]
    previous: Vec<String>,
    legacy: String,
    legacy_restored: String,
    journal: String,
    /// Fingerprint at the baseline revision of a database converted from the legacy schema.
    adopted: String,
    /// Fingerprint at the baseline revision of a database created from the baseline file.
    fresh: String,
    /// Fingerprint after each later revision of a database created from the baseline file.
    #[serde(default)]
    migrated: BTreeMap<String, String>,
    /// Digest of the schema objects each later revision adds, removes or changes. It is the
    /// same for a created and a converted database, so it verifies both.
    #[serde(default)]
    steps: BTreeMap<String, String>,
}

impl Signature {
    /// The fingerprint of a database created from the baseline file, at `revision`.
    fn fresh_at(&self, revision: i32) -> Option<&str> {
        if revision == self.baseline {
            Some(&self.fresh)
        } else {
            self.migrated.get(&revision.to_string()).map(String::as_str)
        }
    }
    /// Whether `hash` is the schema this tool left behind at `revision`. A converted database
    /// differs from a created one in details that no migration changes, so past the baseline
    /// it is compared with the fingerprint recorded when its last migration was applied.
    fn valid(&self, revision: i32, hash: &str, recorded: Option<&str>) -> bool {
        if revision < self.baseline {
            self.previous.iter().any(|previous| previous == hash)
        } else if self.fresh_at(revision) == Some(hash) {
            true
        } else if revision == self.baseline {
            self.adopted == hash
        } else {
            recorded == Some(hash)
        }
    }
}

async fn fingerprint(db: &mut PgConnection) -> Result<String> {
    Ok(sqlx::query_scalar(FINGERPRINT).fetch_one(db).await?)
}

/// The fingerprint query without its final SELECT: the schema objects it hashes.
fn objects() -> Result<&'static str> {
    FINGERPRINT
        .rsplit_once("\nSELECT encode(")
        .map(|(objects, _)| objects)
        .ok_or_else(|| "The fingerprint query has an unexpected shape.".into())
}

/// Remember the schema objects so `change` can tell what the next migration did.
async fn remember(db: &mut PgConnection) -> Result<()> {
    // Both statements are built from the committed fingerprint query alone.
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "DROP TABLE IF EXISTS pg_temp.homelab_schema_before;
        CREATE TEMP TABLE homelab_schema_before ON COMMIT DROP AS {} SELECT kind,name,definition FROM objects",
        objects()?
    )))
    .execute(db)
    .await?;
    Ok(())
}

/// Digest of the schema objects added, removed or changed since `remember`.
async fn change(db: &mut PgConnection) -> Result<String> {
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "{} SELECT encode(sha256(convert_to(COALESCE(jsonb_agg(jsonb_build_array(change,kind,name,definition)
            ORDER BY change COLLATE \"C\",kind COLLATE \"C\",name COLLATE \"C\",definition COLLATE \"C\")::text,'[]'),'UTF8')),'hex')
        FROM ((SELECT 'removed'::text AS change,kind,name,definition FROM pg_temp.homelab_schema_before
               EXCEPT ALL SELECT 'removed',kind,name,definition FROM objects)
            UNION ALL
              (SELECT 'added'::text,kind,name,definition FROM objects
               EXCEPT ALL SELECT 'added',kind,name,definition FROM pg_temp.homelab_schema_before)) changes",
        objects()?
    )))
    .fetch_one(db)
    .await?)
}

async fn has_revision(db: &mut PgConnection) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT to_regclass('homelab_meta.schema_revision') IS NOT NULL",
    )
    .fetch_one(db)
    .await?)
}

/// Apply every migration after `revision` and verify the schema along the way.
/// Returns the revision reached and its fingerprint.
async fn migrate(
    kind: &str,
    sig: &Signature,
    mut revision: i32,
    mut hash: String,
    db: &mut PgConnection,
) -> Result<(i32, String)> {
    // Decided at the first step past the baseline: a database created from the baseline
    // file must match the committed fingerprint of every later revision.
    let mut fresh = None;
    let from = revision;
    for migration in MIGRATIONS
        .iter()
        .filter(|migration| migration.component == kind && migration.revision > from)
    {
        if migration.revision != revision + 1 {
            return Err("The migration list skips a revision.".into());
        }
        if migration.revision > sig.baseline && fresh.is_none() {
            fresh = Some(sig.fresh_at(revision) == Some(hash.as_str()));
        }
        let past = migration.revision > sig.baseline;
        if past {
            remember(&mut *db).await?;
        }
        sqlx::raw_sql(migration.sql).execute(&mut *db).await?;
        revision = migration.revision;
        hash = fingerprint(&mut *db).await?;
        // Past the baseline every database must change by the committed step. One created
        // from the baseline file must also end at the committed fingerprint.
        let step = if past {
            change(&mut *db).await?
        } else {
            String::new()
        };
        let verified = if past {
            sig.steps.get(&revision.to_string()) == Some(&step)
                && (fresh != Some(true) || sig.fresh_at(revision) == Some(hash.as_str()))
        } else {
            sig.valid(revision, &hash, None)
        };
        if !verified {
            return Err(format!(
                "Revision {revision} failed verification with fingerprint {hash} and step {step}. The transaction was rolled back."
            )
            .into());
        }
    }
    Ok((revision, hash))
}

/// Make sure the pgvector types the dashboard schema uses exist in the `vectors` schema.
/// Only a superuser can create the extension. A development or CI database connects as
/// one, so it is created here. In production the database owner is not a superuser and
/// the error says what to run on the database host first.
async fn vectors(db: &mut PgConnection) -> Result<()> {
    let present: bool =
        sqlx::query_scalar("SELECT to_regtype('vectors.halfvec') IS NOT NULL")
            .fetch_one(&mut *db)
            .await?;
    if present {
        return Ok(());
    }
    let superuser: bool =
        sqlx::query_scalar("SELECT rolsuper FROM pg_roles WHERE rolname = current_user")
            .fetch_one(&mut *db)
            .await?;
    if !superuser {
        return Err("The pgvector extension is missing. Install the pgvector package for this PostgreSQL version on the database host, then run as a superuser in this database: CREATE SCHEMA vectors; CREATE EXTENSION vector WITH SCHEMA vectors; GRANT USAGE ON SCHEMA vectors TO the database owner.".into());
    }
    sqlx::raw_sql("CREATE SCHEMA IF NOT EXISTS vectors; CREATE EXTENSION vector WITH SCHEMA vectors;")
        .execute(&mut *db)
        .await?;
    Ok(())
}

async fn update(kind: &str, action: &str, db: &mut PgConnection) -> Result<()> {
    let signatures: BTreeMap<String, Signature> = serde_json::from_str(SIGNATURES)?;
    let sig = signatures
        .get(kind)
        .ok_or("Choose identity or dashboard.")?;
    let listed = MIGRATIONS
        .iter()
        .filter(|migration| migration.component == kind)
        .map(|migration| migration.revision);
    if listed
        .clone()
        .max()
        .unwrap_or(sig.baseline)
        .max(sig.baseline)
        != sig.revision
    {
        return Err(
            "signatures.json and the migration list name different revisions.".into(),
        );
    }
    let mut tx = db.begin().await?;
    sqlx::query("SET LOCAL search_path TO public")
        .execute(&mut *tx)
        .await?;
    if action != "inspect" {
        // Only one bootstrap or conversion can run against this database.
        sqlx::query("SELECT pg_advisory_xact_lock(56431871, 1)")
            .execute(&mut *tx)
            .await?;
    }
    let before = fingerprint(&mut tx).await?;
    let versioned = has_revision(&mut tx).await?;
    let revision = if versioned {
        let revision: i32 = sqlx::query_scalar("SELECT version FROM homelab_meta.schema_revision WHERE singleton AND component=$1")
            .bind(kind).fetch_optional(&mut *tx).await?
            .ok_or("Unexpected database revision, schema or component.")?;
        // The column is added with the first migration past the baseline.
        let recorded: Option<String> = if revision > sig.baseline {
            sqlx::query_scalar("SELECT fingerprint FROM homelab_meta.schema_revision WHERE singleton AND component=$1")
                .bind(kind).fetch_one(&mut *tx).await?
        } else {
            None
        };
        if revision > sig.revision || !sig.valid(revision, &before, recorded.as_deref()) {
            return Err("Unexpected database revision, schema or component.".into());
        }
        if revision == sig.revision {
            println!("{kind}: verified schema revision {}", sig.revision);
            return Ok(());
        }
        if action == "inspect" {
            println!(
                "{kind}: verified revision {revision}; revision {} is available",
                sig.revision
            );
            return Ok(());
        }
        if action != "adopt" {
            return Err(format!(
                "Use adopt during the release write pause to upgrade revision {revision}."
            )
            .into());
        }
        revision
    } else {
        let legacy = before == sig.legacy || before == sig.legacy_restored;
        if legacy {
            let journal:String=sqlx::query_scalar("SELECT encode(sha256(convert_to(string_agg(name||':'||hash,E'\\n' ORDER BY name COLLATE \"C\"),'UTF8')),'hex') FROM drizzle.__drizzle_migrations")
                .fetch_one(&mut *tx).await?;
            if journal != sig.journal {
                return Err("Existing schema has a different migration history.".into());
            }
        }
        match action {
            "inspect"=>{
                println!("{kind}: {} ({before})",if legacy{"compatible existing schema"}else{"unrecognized or empty schema"});
                return Ok(());
            }
            "adopt" if legacy=>{
                if kind=="dashboard"{
                    sqlx::raw_sql(include_str!("../../sql/events.sql")).execute(&mut *tx).await?;
                    sqlx::raw_sql(include_str!("../../sql/access.sql")).execute(&mut *tx).await?;
                }
                // The converted legacy schema is the revision before the first listed migration.
                let revision = listed.clone().min().map_or(sig.baseline, |first| first - 1).min(sig.baseline);
                if !sig.valid(revision, &fingerprint(&mut tx).await?, None) {
                    return Err("Legacy schema did not match its expected converted revision.".into());
                }
                revision
            }
            "adopt"=>return Err("Existing database differs from the verified legacy schema. No conversion was applied.".into()),
            "init"=>{
                let empty:bool=sqlx::query_scalar("SELECT NOT EXISTS(SELECT FROM pg_class WHERE relnamespace='public'::regnamespace)
                    AND NOT EXISTS(SELECT FROM pg_proc WHERE pronamespace='public'::regnamespace)
                    AND NOT EXISTS(SELECT FROM pg_type WHERE typnamespace='public'::regnamespace)
                    AND NOT EXISTS(SELECT FROM pg_namespace WHERE nspname IN ('drizzle','homelab_meta'))").fetch_one(&mut *tx).await?;
                if !empty {return Err("Initialization requires an empty application database.".into());}
                let baseline=match kind{"identity"=>include_str!("../../sql/baseline/identity.sql"),"dashboard"=> include_str!("../../sql/baseline/dashboard.sql"),_=>unreachable!()};
                sqlx::raw_sql(baseline).execute(&mut *tx).await?;
                let created = fingerprint(&mut tx).await?;
                if sig.fresh != created {
                    return Err(format!("The baseline produced fingerprint {created}, not the committed one. The transaction was rolled back.").into());
                }
                sig.baseline
            }
            _=>return Err("Choose inspect, init or adopt.".into()),
        }
    };
    if kind == "dashboard" {
        vectors(&mut tx).await?;
    }
    let start = fingerprint(&mut tx).await?;
    let (reached, after) = migrate(kind, sig, revision, start, &mut tx).await?;
    if reached != sig.revision || !sig.valid(reached, &after, Some(&after)) {
        return Err(
            "Converted schema failed verification. The transaction was rolled back."
                .into(),
        );
    }
    if versioned {
        sqlx::raw_sql(
            "ALTER TABLE homelab_meta.schema_revision ADD COLUMN IF NOT EXISTS fingerprint text",
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE homelab_meta.schema_revision SET version=$1,fingerprint=$3,applied_at=now() WHERE singleton AND component=$2 AND version=$4")
            .bind(reached).bind(kind).bind(&after).bind(revision).execute(&mut *tx).await?;
        tx.commit().await?;
        println!("{kind}: upgraded to revision {reached}");
        return Ok(());
    }
    if action == "adopt" {
        // The old journal has been matched in full. Drop it in this conversion
        // transaction. RESTRICT rolls everything back if the schema owns more.
        sqlx::raw_sql("DROP TABLE drizzle.__drizzle_migrations RESTRICT; DROP SCHEMA drizzle RESTRICT;")
            .execute(&mut *tx).await?;
    }
    sqlx::raw_sql("CREATE SCHEMA homelab_meta;
        CREATE TABLE homelab_meta.schema_revision(singleton boolean PRIMARY KEY CHECK(singleton),
        component text NOT NULL,version integer NOT NULL,applied_at timestamptz NOT NULL DEFAULT now(),
        fingerprint text);").execute(&mut *tx).await?;
    sqlx::query("INSERT INTO homelab_meta.schema_revision(singleton,component,version,fingerprint) VALUES (true,$1,$2,$3)").bind(kind).bind(reached).bind(&after).execute(&mut *tx).await?;
    tx.commit().await?;
    println!("{kind}: verified and recorded schema revision {reached}");
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.len() != 2
        || !matches!(args[0].as_str(), "identity" | "dashboard")
        || !matches!(args[1].as_str(), "inspect" | "adopt" | "init")
    {
        return Err("Usage: homelab-db <identity|dashboard> <inspect|init|adopt>. Connection comes from DATABASE_URL.".into());
    }
    let mut db = PgConnection::connect(&env::var("DATABASE_URL")?).await?;
    update(&args[0], &args[1], &mut db).await
}
