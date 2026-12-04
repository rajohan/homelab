use serde::Deserialize;
use sqlx::{Connection, PgConnection};
use std::{collections::BTreeMap, env, error::Error};
type Result<T> = std::result::Result<T, Box<dyn Error>>;
const FINGERPRINT: &str = include_str!("../../sql/schema-fingerprint.sql");
const SIGNATURES: &str = include_str!("../../sql/baseline/signatures.json");

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Signature {
    legacy: String,
    legacy_restored: String,
    journal: String,
    adopted: String,
    fresh: String,
}

async fn fingerprint(db: &mut PgConnection) -> Result<String> {
    Ok(sqlx::query_scalar(FINGERPRINT).fetch_one(db).await?)
}

async fn has_revision(db: &mut PgConnection) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT to_regclass('homelab_meta.schema_revision') IS NOT NULL",
    )
    .fetch_one(db)
    .await?)
}

async fn update(kind: &str, action: &str, db: &mut PgConnection) -> Result<()> {
    let signatures: BTreeMap<String, Signature> = serde_json::from_str(SIGNATURES)?;
    let sig = signatures
        .get(kind)
        .ok_or("Choose identity or dashboard.")?;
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
    if versioned {
        let matches:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM homelab_meta.schema_revision WHERE singleton AND component=$1 AND version=1)")
            .bind(kind).fetch_one(&mut *tx).await?;
        if !matches || (before != sig.adopted && before != sig.fresh) {
            return Err("Unexpected 1.0 database schema or component.".into());
        }
        println!("{kind}: verified 1.0 schema");
        return Ok(());
    }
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
        }
        _=>return Err("Choose inspect, init or adopt.".into()),
    }
    let after = fingerprint(&mut tx).await?;
    if after != sig.fresh && after != sig.adopted {
        return Err(
            "Converted schema failed verification. The transaction was rolled back."
                .into(),
        );
    }
    if action == "adopt" {
        // The old journal has been matched in full. Drop it in this conversion
        // transaction. RESTRICT rolls everything back if the schema owns more.
        sqlx::raw_sql("DROP TABLE drizzle.__drizzle_migrations RESTRICT; DROP SCHEMA drizzle RESTRICT;")
            .execute(&mut *tx).await?;
    }
    sqlx::raw_sql("CREATE SCHEMA homelab_meta;
        CREATE TABLE homelab_meta.schema_revision(singleton boolean PRIMARY KEY CHECK(singleton),
        component text NOT NULL,version integer NOT NULL,applied_at timestamptz NOT NULL DEFAULT now());").execute(&mut *tx).await?;
    sqlx::query("INSERT INTO homelab_meta.schema_revision(singleton,component,version) VALUES (true,$1,1)").bind(kind).execute(&mut *tx).await?;
    tx.commit().await?;
    println!("{kind}: verified and recorded 1.0 schema");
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
