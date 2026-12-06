use crate::http::contracts::{Recovery, TotpSetup};
use crate::{
    crypto,
    http::Failure,
    sessions::{self, Principal},
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, Row};
use totp_rs::{Algorithm, Builder, Secret, Totp};
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
struct Factor {
    secret: String,
}
#[derive(Serialize, Deserialize)]
struct Enrollment {
    label: String,
    secret: String,
}

fn totp(secret: &str, user: &str) -> Result<Totp, Failure> {
    Builder::new()
        .with_algorithm(Algorithm::SHA1)
        .with_digits(6)
        .with_skew(0)
        .with_step_duration(30)
        .with_secret(Secret::try_from_base32(secret).map_err(|_| Failure::unavailable())?)
        .with_issuer(Some("Homelab"))
        .with_account_name(user)
        .build()
        .map_err(|_| Failure::unavailable())
}

fn counter(secret: &str, user: &str, code: &str) -> Result<Option<i64>, Failure> {
    let clock = Utc::now().timestamp().div_euclid(30);
    let otp = totp(secret, user)?;
    Ok([clock, clock - 1, clock + 1]
        .into_iter()
        .find(|step| otp.check(code, (*step * 30) as u64).is_some()))
}

pub async fn codes(db: &mut PgConnection, user: Uuid) -> Result<Vec<String>, Failure> {
    sqlx::query("DELETE FROM auth_recovery_codes WHERE user_id=$1")
        .bind(user)
        .execute(&mut *db)
        .await?;
    let mut codes = Vec::with_capacity(10);
    for _ in 0..10 {
        let code = crypto::token()?[..20].to_owned();
        sqlx::query("INSERT INTO auth_recovery_codes(user_id,digest) VALUES($1,$2)")
            .bind(user)
            .bind(crypto::digest(&code))
            .execute(&mut *db)
            .await?;
        codes.push(code);
    }
    Ok(codes)
}

pub async fn proof(
    db: &mut PgConnection,
    p: &Principal,
    key: &[u8; 32],
    code: &str,
    recovery: bool,
) -> Result<(), Failure> {
    if recovery {
        let count =
            sqlx::query("DELETE FROM auth_recovery_codes WHERE user_id=$1 AND digest=$2")
                .bind(p.user)
                .bind(crypto::digest(code))
                .execute(&mut *db)
                .await?
                .rows_affected();
        if count != 1 {
            return Err(Failure::proof());
        }
    } else {
        let factors=sqlx::query("SELECT id,counter,encrypted_data FROM auth_factors WHERE user_id=$1 AND kind='totp' ORDER BY created_at").bind(p.user).fetch_all(&mut *db).await?;
        let mut verified = false;
        for factor in factors {
            let id: Uuid = factor.try_get("id")?;
            let data: Factor = crypto::open(
                key,
                &format!("factor:{id}"),
                factor.try_get("encrypted_data")?,
            )?;
            let last: i64 = factor.try_get("counter")?;
            if let Some(step) =
                counter(&data.secret, &p.username, code)?.filter(|step| *step > last)
            {
                let updated = sqlx::query(
                    "UPDATE auth_factors SET counter=$2,last_used_at=now() WHERE id=$1 AND counter<$2",
                )
                .bind(id)
                .bind(step)
                .execute(&mut *db)
                .await?;
                if updated.rows_affected() == 1 {
                    verified = true;
                    break;
                }
            }
        }
        if !verified {
            return Err(Failure::proof());
        }
    }
    sessions::complete_mfa(db, p).await?;
    sessions::audit(
        db,
        p.user,
        if recovery {
            "recovery_code_used"
        } else {
            "totp_verified"
        },
    )
    .await
}

/// Under the enrollment user lock, select a free slot or reuse one unusable key at capacity.
pub async fn enrollment_slot(
    db: &mut PgConnection,
    user: Uuid,
    unusable_key: Option<Uuid>,
) -> Result<Option<Uuid>, Failure> {
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM auth_factors WHERE user_id=$1")
            .bind(user)
            .fetch_one(db)
            .await?;
    const LIMIT: i64 = 8;
    if count < LIMIT {
        return Ok(None);
    }
    if count == LIMIT && unusable_key.is_some() {
        return Ok(unusable_key);
    }
    Err(Failure(
        409,
        "FACTOR_LIMIT",
        "Remove an unused security method first.",
    ))
}

pub async fn begin_totp(
    db: &mut PgConnection,
    p: &Principal,
    key: &[u8; 32],
    label: String,
) -> Result<TotpSetup, Failure> {
    enrollment_slot(db, p.user, None).await?;
    let secret = Secret::new_stack(crypto::random::<20>()?).to_base32();
    let token = crate::challenges::issue(
        db,
        key,
        p.user,
        Some(p.session),
        "totp-enrollment",
        300,
        &Enrollment {
            label,
            secret: secret.clone(),
        },
    )
    .await?;
    let uri = totp(&secret, &p.username)?
        .to_url()
        .map_err(|_| Failure::unavailable())?;
    Ok(TotpSetup {
        token,
        secret,
        uri: uri.to_string(),
    })
}

pub async fn finish_totp(
    db: &mut PgConnection,
    p: &Principal,
    key: &[u8; 32],
    token: &str,
    code: &str,
) -> Result<Recovery, Failure> {
    enrollment_slot(db, p.user, None).await?;
    let enrollment: Enrollment = crate::challenges::take(
        db,
        key,
        p.user,
        Some(p.session),
        "totp-enrollment",
        token,
    )
    .await?;
    let step = counter(&enrollment.secret, &p.username, code)?.ok_or(Failure::proof())?;
    let id = Uuid::now_v7();
    let record = crypto::seal(
        key,
        &format!("factor:{id}"),
        &Factor {
            secret: enrollment.secret,
        },
    )?;
    sqlx::query("INSERT INTO auth_factors(id,user_id,kind,label,encrypted_data,counter,created_at,last_used_at) VALUES($1,$2,'totp',$3,$4,$5,now(),now())").bind(id).bind(p.user).bind(enrollment.label).bind(record).bind(step).execute(&mut *db).await?;
    sessions::audit(db, p.user, "totp_enrolled").await?;
    after_enroll(db, key, p).await
}

/// The session a zero-factor account's sign-in replaces once its first method exists.
pub const REPLACES: &str = "session-replacement";

pub async fn after_enroll(
    db: &mut PgConnection,
    key: &[u8; 32],
    p: &Principal,
) -> Result<Recovery, Failure> {
    sessions::complete_mfa(db, p).await?;
    let recovery = if p.methods.is_empty() {
        let others: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM auth_sessions WHERE user_id=$1 AND id<>$2",
        )
        .bind(p.user)
        .bind(p.session)
        .fetch_all(&mut *db)
        .await?;
        sessions::revoke(db, &others).await?;
        // A requested new sign-in that changed to this account kept the session this
        // browser held before, in case the registration was abandoned. Replace it now.
        let replaced: Vec<Uuid> =
            crate::challenges::take_all(db, key, p.user, p.session, REPLACES).await?;
        for previous in replaced {
            sessions::replace(db, p.user, previous).await?;
        }
        // The session was only allowed to register this method. End what applications
        // were issued for it, so the dashboard signs in again and gets new credentials
        // for the session that is now verified.
        let grants: Vec<String> = sqlx::query_scalar(
            "SELECT grant_id FROM auth_grant_sessions WHERE session_id=$1",
        )
        .bind(p.session)
        .fetch_all(&mut *db)
        .await?;
        sessions::revoke_grants(db, &grants).await?;
        codes(db, p.user).await?
    } else {
        Vec::new()
    };
    Ok(Recovery {
        recovery_codes: recovery,
    })
}
