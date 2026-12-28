use crate::http::contracts::Recovery;
use crate::{
    config::Configuration,
    crypto, factor,
    http::Failure,
    sessions::{self, Principal},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sqlx::{PgConnection, Row};
use uuid::Uuid;
use webauthn_rs::prelude::*;
use webauthn_rs_core::{
    internals::AuthenticatorData,
    proto::{AuthenticatorTransport, CredentialV3, Registration, UserVerificationPolicy},
};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Factor {
    public_key: String,
    transports: Vec<AuthenticatorTransport>,
    #[serde(default)]
    backup_eligible: bool,
    #[serde(default)]
    backup_state: bool,
}

#[derive(Serialize, Deserialize)]
struct Ceremony<S> {
    origin: String,
    state: S,
}

fn site(cfg: &Configuration, origin: &str) -> Result<Webauthn, Failure> {
    let origin = Url::parse(origin).map_err(|_| Failure::invalid())?;
    WebauthnBuilder::new(&cfg.rp_id, &origin)
        .map_err(|_| Failure::unavailable())?
        .rp_name("Homelab")
        .build()
        .map_err(|_| Failure::unavailable())
}

impl Factor {
    fn transport_hints(&self) -> Option<Vec<AuthenticatorTransport>> {
        use AuthenticatorTransport::{Nfc, Unknown, Usb};

        // Enrollment through one connector can omit the other on a dual-mode key.
        // In that case let the browser discover transports without inventing hints.
        let hints = &self.transports;
        (!hints.is_empty()
            && !hints.contains(&Unknown)
            && hints.contains(&Usb) == hints.contains(&Nfc))
        .then(|| hints.clone())
    }

    fn credential(&self, id: &str, counter: i64) -> Result<Option<Passkey>, Failure> {
        let bytes = B64
            .decode(&self.public_key)
            .map_err(|_| Failure::unavailable())?;
        let value: serde_cbor_2::Value =
            serde_cbor_2::from_slice(&bytes).map_err(|_| Failure::unavailable())?;
        let key = match COSEKey::try_from(&value) {
            Ok(key) => key,
            Err(
                WebauthnError::COSEKeyInvalidAlgorithm
                | WebauthnError::COSEKeyInvalidType
                | WebauthnError::SshPublicKeyEDUnsupported,
            ) => return Ok(None),
            Err(_) => return Err(Failure::unavailable()),
        };
        let mut stored = Credential::from(CredentialV3 {
            cred_id: B64.decode(id).map_err(|_| Failure::unavailable())?,
            cred: key,
            counter: counter.try_into().map_err(|_| Failure::unavailable())?,
            verified: true,
            registration_policy: UserVerificationPolicy::Required,
        });
        stored.transports = self.transport_hints();
        stored.backup_eligible = self.backup_eligible;
        stored.backup_state = self.backup_state;
        Ok(Some(Passkey::from(stored)))
    }
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RegistrationOptions {
    token: String,
    #[schemars(schema_with = "crate::http::contracts::registration_options")]
    options: webauthn_rs_core::proto::PublicKeyCredentialCreationOptions,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct AuthenticationOptions {
    token: String,
    #[schemars(schema_with = "crate::http::contracts::authentication_options")]
    options: webauthn_rs_core::proto::PublicKeyCredentialRequestOptions,
}

async fn issue<S: Serialize>(
    db: &mut PgConnection,
    p: &Principal,
    key: &[u8; 32],
    purpose: &str,
    origin: &str,
    state: S,
) -> Result<String, Failure> {
    crate::challenges::issue(
        db,
        key,
        p.user,
        Some(p.session),
        purpose,
        300,
        &Ceremony {
            origin: origin.into(),
            state,
        },
    )
    .await
}
async fn take<S: DeserializeOwned>(
    db: &mut PgConnection,
    p: &Principal,
    key: &[u8; 32],
    purpose: &str,
    origin: &str,
    token: &str,
) -> Result<S, Failure> {
    if token.len() != 43 {
        return Err(Failure::invalid());
    }
    let ceremony: Ceremony<S> =
        crate::challenges::take(db, key, p.user, Some(p.session), purpose, token).await?;
    if ceremony.origin != origin {
        return Err(Failure::proof());
    }
    Ok(ceremony.state)
}

pub async fn registration(
    db: &mut PgConnection,
    p: &Principal,
    cfg: &Configuration,
    origin: &str,
) -> Result<RegistrationOptions, Failure> {
    // A key that can no longer sign in must be able to register a replacement.
    let keys = registered_keys(db, p.user, &cfg.encryption_key).await?;
    factor::enrollment_slot(db, p.user, keys.oldest_unusable).await?;
    let excluded = keys
        .usable
        .iter()
        .map(|key| key.cred_id().clone())
        .collect();
    let (options, state) = site(cfg, origin)?
        .start_passkey_registration(p.user, &p.username, &p.username, Some(excluded))
        .map_err(|_| Failure::unavailable())?;
    let token = issue(
        db,
        p,
        &cfg.encryption_key,
        "webauthn-enrollment",
        origin,
        state,
    )
    .await?;
    Ok(RegistrationOptions {
        token,
        options: options.public_key,
    })
}

pub async fn enroll(
    db: &mut PgConnection,
    p: &Principal,
    cfg: &Configuration,
    origin: &str,
    token: &str,
    label: &str,
    r: RegisterPublicKeyCredential,
) -> Result<Recovery, Failure> {
    let state: PasskeyRegistration = take(
        db,
        p,
        &cfg.encryption_key,
        "webauthn-enrollment",
        origin,
        token,
    )
    .await?;
    let validated = site(cfg, origin)?
        .finish_passkey_registration(&r, &state)
        .map_err(|_| Failure::proof())?;
    let credential: Credential = validated.into();
    // Keep the COSE public-key representation read by both the existing and Rust services.
    #[derive(Deserialize)]
    struct Attestation<'a> {
        #[serde(rename = "authData", borrow)]
        auth_data: &'a [u8],
    }
    let encoded: Attestation<'_> =
        serde_cbor_2::from_slice(&r.response.attestation_object)
            .map_err(|_| Failure::proof())?;
    let auth = AuthenticatorData::<Registration>::try_from(encoded.auth_data)
        .map_err(|_| Failure::proof())?;
    let data = auth.acd.ok_or(Failure::proof())?;
    if data.credential_id != credential.cred_id
        || credential.cred_id != r.raw_id
        || B64.encode(&r.raw_id) != r.id
    {
        return Err(Failure::proof());
    }
    let key = serde_cbor_2::to_vec(&data.credential_pk).map_err(|_| Failure::proof())?;
    let id = Uuid::now_v7();
    let stored = Factor {
        public_key: B64.encode(key),
        transports: r.response.transports.unwrap_or_default(),
        backup_eligible: credential.backup_eligible,
        backup_state: credential.backup_state,
    };
    let encrypted = crypto::seal(&cfg.encryption_key, &format!("factor:{id}"), &stored)?;
    // Recheck capacity under this request's user lock. A concurrent ceremony may have finished.
    let keys = registered_keys(db, p.user, &cfg.encryption_key).await?;
    let replacing = factor::enrollment_slot(db, p.user, keys.oldest_unusable).await?;
    if let Some(old) = replacing {
        crate::account::remove_factor(db, p, old).await?;
    }
    let inserted=sqlx::query("INSERT INTO auth_factors(id,user_id,kind,label,credential_id,encrypted_data,counter,created_at) VALUES($1,$2,'webauthn',$3,$4,$5,$6,now()) ON CONFLICT(credential_id) DO NOTHING")
        .bind(id).bind(p.user).bind(label).bind(r.id).bind(encrypted).bind(i64::from(credential.counter)).execute(&mut *db).await?.rows_affected();
    if inserted != 1 {
        return Err(Failure::proof());
    }
    let event = if replacing.is_some() {
        "unsupported_webauthn_replaced"
    } else {
        "webauthn_enrolled"
    };
    sessions::audit(db, p.user, event).await?;
    factor::after_enroll(db, &cfg.encryption_key, p).await
}

#[derive(Default)]
struct RegisteredKeys {
    usable: Vec<Passkey>,
    oldest_unusable: Option<Uuid>,
}

async fn registered_keys(
    db: &mut PgConnection,
    user: Uuid,
    encryption_key: &[u8; 32],
) -> Result<RegisteredKeys, Failure> {
    let rows=sqlx::query("SELECT id,credential_id,encrypted_data,counter FROM auth_factors WHERE user_id=$1 AND kind='webauthn' ORDER BY created_at,id").bind(user).fetch_all(&mut *db).await?;
    let mut keys = RegisteredKeys::default();
    for row in rows {
        let id: Uuid = row.try_get("id")?;
        let factor: Factor = crypto::open(
            encryption_key,
            &format!("factor:{id}"),
            row.try_get("encrypted_data")?,
        )?;
        match factor.credential(row.try_get("credential_id")?, row.try_get("counter")?)? {
            Some(key) => keys.usable.push(key),
            None => {
                keys.oldest_unusable.get_or_insert(id);
            }
        }
    }
    Ok(keys)
}

pub async fn authentication(
    db: &mut PgConnection,
    p: &Principal,
    cfg: &Configuration,
    origin: &str,
) -> Result<AuthenticationOptions, Failure> {
    let keys = registered_keys(db, p.user, &cfg.encryption_key).await?;
    if keys.usable.is_empty() && keys.oldest_unusable.is_none() {
        return Err(Failure::proof());
    }
    if keys.usable.is_empty() {
        return Err(Failure(
            409,
            "SECURITY_KEY_SETUP_REQUIRED",
            "Use a recovery code or another verification method, then register your security key again in Settings.",
        ));
    }
    let (options, state) = site(cfg, origin)?
        .start_passkey_authentication(&keys.usable)
        .map_err(|_| Failure::proof())?;
    let token =
        issue(db, p, &cfg.encryption_key, "webauthn-proof", origin, state).await?;
    Ok(AuthenticationOptions {
        token,
        options: options.public_key,
    })
}
pub async fn verify(
    db: &mut PgConnection,
    p: &Principal,
    cfg: &Configuration,
    origin: &str,
    token: &str,
    r: PublicKeyCredential,
) -> Result<(), Failure> {
    let state: PasskeyAuthentication =
        take(db, p, &cfg.encryption_key, "webauthn-proof", origin, token).await?;
    let checked = site(cfg, origin)?
        .finish_passkey_authentication(&r, &state)
        .map_err(|_| Failure::proof())?;
    let credential_id = B64.encode(checked.cred_id());
    if credential_id != r.id || !checked.user_verified() {
        return Err(Failure::proof());
    }
    let row=sqlx::query("SELECT id,encrypted_data,counter FROM auth_factors WHERE user_id=$1 AND credential_id=$2 AND kind='webauthn'").bind(p.user).bind(credential_id).fetch_optional(&mut *db).await?.ok_or(Failure::proof())?;
    let previous: i64 = row.try_get("counter")?;
    let counter = i64::from(checked.counter());
    // A second assertion can finish against an older challenge snapshot under the user lock.
    if (counter != 0 || previous != 0) && counter <= previous {
        return Err(Failure::proof());
    }
    let id: Uuid = row.try_get("id")?;
    let purpose = format!("factor:{id}");
    let mut data: Factor = crypto::open(
        &cfg.encryption_key,
        &purpose,
        row.try_get("encrypted_data")?,
    )?;
    data.backup_eligible = checked.backup_eligible();
    data.backup_state = checked.backup_state();
    let encoded = crypto::seal(&cfg.encryption_key, &purpose, &data)?;
    sqlx::query("UPDATE auth_factors SET counter=$2,last_used_at=now(),encrypted_data=$3 WHERE id=$1").bind(id).bind(counter).bind(encoded).execute(&mut *db).await?;
    sessions::complete_mfa(db, p).await?;
    sessions::audit(db, p.user, "webauthn_verified").await
}
