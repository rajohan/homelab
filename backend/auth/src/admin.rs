use crate::http::contracts::{PASSWORD_MAX, PASSWORD_MIN};
use crate::{config::Configuration, crypto, email, http::Failure, sessions};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use std::io::Read;
use uuid::Uuid;

type Error = Box<dyn std::error::Error>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateUser {
    id: Option<Uuid>,
    username: String,
    password: String,
    email: String,
    #[serde(default = "default_groups")]
    groups: Vec<String>,
}
fn default_groups() -> Vec<String> {
    vec!["admins".into()]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecoverUser {
    username: String,
    password: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Rotate {
    next_encryption_key: String,
}

fn input<T: DeserializeOwned>() -> Result<T, Error> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .lock()
        .take(16385)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 16384 {
        return Err("Private input is too long".into());
    }
    Ok(serde_json::from_slice(&bytes)?)
}

fn identifier(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'_'
        })
}

fn password_hash(name: &str, password: &str) -> Result<String, Failure> {
    if !identifier(name)
        || !name.as_bytes()[0].is_ascii_alphanumeric()
        || !(PASSWORD_MIN..=PASSWORD_MAX).contains(&password.encode_utf16().count())
    {
        return Err(Failure::invalid());
    }
    crypto::hash(password)
}

async fn create(
    db: &mut PgConnection,
    cfg: &Configuration,
    input: CreateUser,
) -> Result<(), Failure> {
    if !input.groups.iter().all(|group| identifier(group)) {
        return Err(Failure::invalid());
    }
    let hash = password_hash(&input.username, &input.password)?;
    let id = input.id.unwrap_or_else(Uuid::now_v7);
    let address = email::address(input.email)?;
    sqlx::query("INSERT INTO auth_users(id, username, password_hash, email, email_verified, groups, created_at)
                 VALUES ($1, $2, $3, $4, false, $5, now())")
        .bind(id).bind(input.username).bind(hash).bind(&address).bind(json!(input.groups))
        .execute(&mut *db).await?;
    email::queue_verification(db, cfg, id, None, address).await
}

async fn recover(
    db: &mut PgConnection,
    input: RecoverUser,
    reset_mfa: bool,
) -> Result<(), Failure> {
    let hash = password_hash(&input.username, &input.password)?;
    let user: Uuid =
        sqlx::query_scalar("SELECT id FROM auth_users WHERE username=$1 FOR UPDATE")
            .bind(input.username)
            .fetch_one(&mut *db)
            .await?;
    sqlx::query("UPDATE auth_users SET password_hash=$1 WHERE id=$2")
        .bind(hash)
        .bind(user)
        .execute(&mut *db)
        .await?;
    let active = sqlx::query_scalar("SELECT id FROM auth_sessions WHERE user_id=$1")
        .bind(user)
        .fetch_all(&mut *db)
        .await?;
    sessions::revoke(db, &active).await?;
    sqlx::query("DELETE FROM auth_challenges WHERE user_id=$1")
        .bind(user)
        .execute(&mut *db)
        .await?;
    if reset_mfa {
        sqlx::query("DELETE FROM auth_factors WHERE user_id=$1")
            .bind(user)
            .execute(&mut *db)
            .await?;
        sqlx::query("DELETE FROM auth_recovery_codes WHERE user_id=$1")
            .bind(user)
            .execute(&mut *db)
            .await?;
    }
    sessions::audit(
        db,
        user,
        if reset_mfa {
            "operator_mfa_recovery"
        } else {
            "operator_password_recovery"
        },
    )
    .await
}

fn keys() -> Result<(), Error> {
    let mut signing = jose_rs::jwk::generate_rsa(3072)?;
    signing.kid = Some(Uuid::now_v7().to_string());
    signing.use_ = Some("sig".into());
    signing.alg = Some("RS256".into());
    println!(
        "{}",
        json!({
            "HOMELAB_AUTH_ENCRYPTION_KEY": STANDARD.encode(crypto::random::<32>()?),
            "HOMELAB_AUTH_COOKIE_KEY": crypto::token()?,
            "HOMELAB_AUTH_PROXY_KEY": crypto::token()?,
            "HOMELAB_AUTH_JWKS": json!({"keys":[signing]}).to_string(),
            "HOMELAB_DASHBOARD_SESSION_KEY": STANDARD.encode(crypto::random::<32>()?)
        })
    );
    Ok(())
}

pub async fn run(args: &[String]) -> Result<(), Error> {
    let cmd = args.iter().map(String::as_str).collect::<Vec<_>>();
    if cmd == ["generate-keys"] {
        return keys();
    }
    if !matches!(
        cmd.as_slice(),
        ["create-user"]
            | ["recover-user"]
            | ["recover-user", "--reset-mfa"]
            | ["rotate-data-key", "--check" | "--service-stopped"]
    ) {
        return Err("Use create-user, recover-user [--reset-mfa], generate-keys or rotate-data-key --check|--service-stopped. Use homelab-db identity init|adopt for the schema.".into());
    }
    let cfg = Configuration::load()?;
    let pool = PgPool::connect_with(cfg.database.clone()).await?;
    let mut tx = pool.begin().await?;
    match cmd[0] {
        "create-user" => create(&mut tx, &cfg, input()?).await?,
        "recover-user" => recover(&mut tx, input()?, cmd.len() == 2).await?,
        _ => {
            let request: Rotate = input()?;
            let replacement: [u8; 32] = STANDARD
                .decode(request.next_encryption_key)?
                .try_into()
                .map_err(|_| "Expected a 32-byte replacement key")?;
            let apply = cmd[1] == "--service-stopped";
            let counts = crate::rotation::rotate(
                &mut tx,
                &cfg.encryption_key,
                &replacement,
                apply,
            )
            .await?;
            tx.commit().await?;
            println!(
                "{}",
                json!({"mode": if apply {"applied"} else {"checked"}, "counts": counts})
            );
            return Ok(());
        }
    }
    tx.commit().await?;
    println!("Administrative operation completed.");
    Ok(())
}
