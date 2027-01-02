use serde::Deserialize;
use sqlx::{Connection, PgConnection};
use std::{collections::BTreeMap, env, error::Error};
type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;
const FINGERPRINT: &str = include_str!("../../sql/schema-fingerprint.sql");
const SIGNATURES: &str = include_str!("../../sql/baseline/signatures.json");

/// One transition between supported revisions, including upgrades to a new baseline.
struct Migration {
    component: &'static str,
    revision: i32,
    sql: &'static str,
}

// Revision 27 is the last shipped 1.x schema. Revisions 28–42 were development only.
const MIGRATIONS: &[Migration] = &[
    Migration {
        component: "dashboard",
        revision: 43,
        sql: include_str!("../../sql/migrations/dashboard/0043-from-1.18.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 44,
        sql: include_str!("../../sql/migrations/dashboard/0044-chatgpt-account.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 45,
        sql: include_str!("../../sql/migrations/dashboard/0045-editor-sync.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 46,
        sql: include_str!("../../sql/migrations/dashboard/0046-knowledge.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 47,
        sql: include_str!("../../sql/migrations/dashboard/0047-wake-settings.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 48,
        sql: include_str!("../../sql/migrations/dashboard/0048-scheduled-flows.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 49,
        sql: include_str!("../../sql/migrations/dashboard/0049-live-voice.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 50,
        sql: include_str!("../../sql/migrations/dashboard/0050-computer-actions.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 51,
        sql: include_str!("../../sql/migrations/dashboard/0051-chat-computer.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 52,
        sql: include_str!("../../sql/migrations/dashboard/0052-computer-sequences.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 53,
        sql: include_str!("../../sql/migrations/dashboard/0053-api-access.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 54,
        sql: include_str!("../../sql/migrations/dashboard/0054-dashboard-calls.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 55,
        sql: include_str!("../../sql/migrations/dashboard/0055-mira-profile.sql"),
    },
    Migration {
        component: "dashboard",
        revision: 56,
        sql: include_str!("../../sql/migrations/dashboard/0056-schedule-mail.sql"),
    },
];

#[derive(Deserialize)]
struct Signature {
    baseline: i32,
    revision: i32,
    fingerprints: BTreeMap<i32, String>,
    steps: BTreeMap<i32, String>,
}

impl Signature {
    /// Every supported revision after the oldest has one ordered transition.
    /// Fresh installs start at the baseline and skip earlier transitions.
    fn validate(&self, kind: &str) -> Result<()> {
        let targets = self.fingerprints.keys().skip(1);
        let migrations = MIGRATIONS
            .iter()
            .filter(|migration| migration.component == kind)
            .map(|migration| &migration.revision);
        if !self.fingerprints.contains_key(&self.baseline)
            || self.fingerprints.keys().next_back() != Some(&self.revision)
            || self.steps.keys().ne(targets.clone())
            || migrations.ne(targets)
        {
            return Err(
                "signatures.json and the migration list name different revisions.".into(),
            );
        }
        Ok(())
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
    let fresh = sig.fingerprints.get(&revision) == Some(&hash);
    let from = revision;
    for migration in MIGRATIONS
        .iter()
        .filter(|migration| migration.component == kind && migration.revision > from)
    {
        remember(db).await?;
        sqlx::raw_sql(migration.sql).execute(&mut *db).await?;
        revision = migration.revision;
        hash = fingerprint(db).await?;
        let step = change(db).await?;
        if sig.steps.get(&revision) != Some(&step)
            || (fresh && sig.fingerprints.get(&revision) != Some(&hash))
        {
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

async fn update(kind: &str, action: &str, tx: &mut PgConnection) -> Result<String> {
    let signatures: BTreeMap<String, Signature> = serde_json::from_str(SIGNATURES)?;
    let sig = signatures
        .get(kind)
        .ok_or("Choose identity or dashboard.")?;
    sig.validate(kind)?;
    if action == "inspect" {
        sqlx::query("SET TRANSACTION READ ONLY")
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("SET LOCAL search_path TO public")
        .execute(&mut *tx)
        .await?;
    if action != "inspect" {
        // Only one bootstrap or upgrade can run against this database.
        sqlx::query("SELECT pg_advisory_xact_lock(56431871, 1)")
            .execute(&mut *tx)
            .await?;
    }
    let versioned = has_revision(tx).await?;
    let (revision, start, recorded) = if versioned {
        // Older identity databases at revision 1 have no fingerprint column.
        let (revision, recorded): (i32, Option<String>) = sqlx::query_as(
            "SELECT version, to_jsonb(r)->>'fingerprint' FROM homelab_meta.schema_revision r
             WHERE singleton AND component=$1"
        ).bind(kind).fetch_optional(&mut *tx).await?
            .ok_or("Unexpected database component or missing revision.")?;
        let expected = sig.fingerprints.get(&revision).ok_or_else(|| {
            format!("Unsupported {kind} schema revision {revision}. Check the upgrade path in docs/operations.md.")
        })?;
        let hash = fingerprint(tx).await?;
        // A recorded digest must agree with the schema. A converted 1.x dashboard
        // can have a distinct digest, but never one known to belong to another revision.
        let valid = if &hash == expected {
            recorded.as_ref().is_none_or(|saved| saved == &hash)
        } else {
            kind == "dashboard"
                && recorded.as_ref() == Some(&hash)
                && !sig.fingerprints.values().any(|known| known == &hash)
        };
        if !valid {
            return Err("Unexpected database revision, schema or component.".into());
        }
        if kind == "dashboard" {
            // The public schema fingerprint cannot verify grants after a restore.
            sqlx::query("SELECT '[1]'::vectors.halfvec OPERATOR(vectors.<=>) '[1]'::vectors.halfvec")
                .execute(&mut *tx)
                .await?;
        }
        if revision == sig.revision {
            return Ok(format!("{kind}: verified schema revision {revision}"));
        }
        if action == "inspect" {
            return Ok(format!(
                "{kind}: verified revision {revision}; revision {} is available",
                sig.revision
            ));
        }
        if action != "adopt" {
            return Err(format!(
                "Use adopt during the release write pause to upgrade revision {revision}."
            )
            .into());
        }
        (revision, hash, recorded)
    } else {
        if action == "inspect" {
            return Ok(format!(
                "{kind}: unversioned or empty schema ({})",
                fingerprint(tx).await?
            ));
        }
        if action != "init" {
            return Err("No versioned database found. Convert older installations with Homelab 1.18.0 before upgrading.".into());
        }
        let empty: bool = sqlx::query_scalar(
            "SELECT NOT EXISTS(SELECT FROM pg_class WHERE relnamespace='public'::regnamespace)
             AND NOT EXISTS(SELECT FROM pg_proc WHERE pronamespace='public'::regnamespace)
             AND NOT EXISTS(SELECT FROM pg_type WHERE typnamespace='public'::regnamespace)
             AND NOT EXISTS(SELECT FROM pg_namespace WHERE nspname IN ('drizzle','homelab_meta'))"
        ).fetch_one(&mut *tx).await?;
        if !empty {
            return Err("Initialization requires an empty application database.".into());
        }
        let baseline = match kind {
            "identity" => include_str!("../../sql/baseline/identity.sql"),
            "dashboard" => {
                vectors(tx).await?;
                include_str!("../../sql/baseline/dashboard.sql")
            }
            _ => unreachable!(),
        };
        sqlx::raw_sql(baseline).execute(&mut *tx).await?;
        let created = fingerprint(tx).await?;
        if sig.fingerprints.get(&sig.baseline) != Some(&created) {
            return Err(
                format!("Unexpected {kind} baseline fingerprint {created}.").into()
            );
        }
        (sig.baseline, created, None)
    };
    let (reached, after) = migrate(kind, sig, revision, start, tx).await?;
    if versioned {
        sqlx::raw_sql(
            "ALTER TABLE homelab_meta.schema_revision ADD COLUMN IF NOT EXISTS fingerprint text",
        )
        .execute(&mut *tx)
        .await?;
        // An external writer may not use the upgrade tool's advisory lock.
        let updated = sqlx::query(
            "UPDATE homelab_meta.schema_revision SET version=$1, fingerprint=$2, applied_at=now()
             WHERE singleton AND component=$3 AND version=$4 AND fingerprint IS NOT DISTINCT FROM $5",
        )
        .bind(reached)
        .bind(&after)
        .bind(kind)
        .bind(revision)
        .bind(recorded)
        .execute(&mut *tx)
        .await?;
        if updated.rows_affected() != 1 {
            return Err("Schema revision changed during upgrade. Rolling back.".into());
        }
        return Ok(format!("{kind}: upgraded to revision {reached}"));
    }
    sqlx::raw_sql("CREATE SCHEMA homelab_meta;
        CREATE TABLE homelab_meta.schema_revision(singleton boolean PRIMARY KEY CHECK(singleton),
        component text NOT NULL,version integer NOT NULL,applied_at timestamptz NOT NULL DEFAULT now(),
        fingerprint text);").execute(&mut *tx).await?;
    sqlx::query("INSERT INTO homelab_meta.schema_revision(singleton,component,version,fingerprint) VALUES (true,$1,$2,$3)").bind(kind).bind(reached).bind(&after).execute(&mut *tx).await?;
    Ok(format!(
        "{kind}: verified and recorded schema revision {reached}"
    ))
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
    let result = db
        .transaction(move |tx| {
            Box::pin(async move { update(&args[0], &args[1], tx).await })
        })
        .await;
    // Terminate the session explicitly. The transaction outcome is authoritative.
    let _ = db.close().await;
    println!("{}", result?);
    Ok(())
}
