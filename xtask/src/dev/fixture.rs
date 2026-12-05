use super::{
    Result,
    process::{Environment, isolated, private_output},
};
use aes_gcm::{
    Aes256Gcm, KeyInit,
    aead::{Aead, Payload},
};
use argon2::{Algorithm, Argon2, Params, PasswordHasher, Version};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use totp_rs::{Builder, Secret};
use uuid::Uuid;

const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
pub(super) const PASSWORD: &str = "Development-only-password-123!";
pub(super) fn random<const N: usize>() -> Result<[u8; N]> {
    let mut value = [0; N];
    getrandom::fill(&mut value)
        .map_err(|_| "Could not generate disposable key material.")?;
    Ok(value)
}
pub(super) fn secret() -> Result<String> {
    Ok(URL_SAFE_NO_PAD.encode(random::<32>()?))
}
pub(super) fn code() -> Result<String> {
    let totp = Builder::new()
        .with_secret(Secret::try_from_base32(SECRET)?)
        .with_issuer(Some("Homelab"))
        .with_account_name("developer")
        .build()?;
    Ok(totp.generate_current().to_string())
}

pub(super) fn keys(auth: &Path) -> Result<Environment> {
    let mut command = isolated(auth, &Environment::new());
    command.arg("generate-keys");
    Ok(serde_json::from_str(&private_output(
        command,
        "Generate disposable identity keys",
    )?)?)
}

pub(super) async fn identity(env: &Environment, user: Uuid) -> Result<()> {
    let hash = Argon2::new(
        Algorithm::Argon2id,
        Version::V0x13,
        Params::new(65_536, 3, 1, None)?,
    )
    .hash_password_with_salt(PASSWORD.as_bytes(), &random::<16>()?)?
    .to_string();
    let factor = Uuid::now_v7();
    let nonce = random::<12>()?;
    let cipher =
        Aes256Gcm::new_from_slice(&STANDARD.decode(&env["HOMELAB_AUTH_ENCRYPTION_KEY"])?)
            .map_err(|_| "Invalid preview data key.")?;
    let encrypted = cipher
        .encrypt(
            (&nonce).into(),
            Payload {
                msg: &serde_json::to_vec(&json!({"secret":SECRET}))?,
                aad: format!("factor:{factor}").as_bytes(),
            },
        )
        .map_err(|_| "Could not create preview authenticator.")?;
    let (body, tag) = encrypted.split_at(encrypted.len() - 16);
    let envelope = format!(
        "v1.{}.{}.{}",
        URL_SAFE_NO_PAD.encode(nonce),
        URL_SAFE_NO_PAD.encode(tag),
        URL_SAFE_NO_PAD.encode(body)
    );
    let mut db = PgConnection::connect(&env["HOMELAB_AUTH_DATABASE_URL"]).await?;
    let mut tx = db.begin().await?;
    sqlx::query("INSERT INTO auth_users(id,username,email,password_hash,groups,created_at) VALUES($1,'developer','developer@example.test',$2,'[\"admins\"]'::jsonb,now())")
        .bind(user).bind(hash).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO auth_factors(id,user_id,kind,label,encrypted_data,created_at) VALUES($1,$2,'totp','Disposable preview authenticator',$3,now())").bind(factor).bind(user).bind(envelope).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

pub(super) struct TokenFile {
    file: PathBuf,
    marker: PathBuf,
}
impl TokenFile {
    pub fn write(path: PathBuf, token: &str) -> Result<Self> {
        if !path.is_absolute() {
            return Err(
                "Choose a new absolute file in a private preview directory.".into()
            );
        }
        let mut marker = path.as_os_str().to_owned();
        marker.push(".stop");
        let marker = PathBuf::from(marker);
        match fs::symlink_metadata(&marker) {
            Ok(_) => {
                return Err(
                    "Choose a new preview credential path without a stop marker.".into(),
                );
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut output = options.open(&path)?;
        let guard = Self { file: path, marker };
        #[cfg(windows)]
        super::process::private_access(&guard.file, false)?;
        output.write_all(token.as_bytes())?;
        Ok(guard)
    }
    pub fn stopped(&self) -> bool {
        self.marker.is_file()
    }
}
impl Drop for TokenFile {
    fn drop(&mut self) {
        for file in [&self.file, &self.marker] {
            if let Err(err) = fs::remove_file(file)
                && err.kind() != std::io::ErrorKind::NotFound
            {
                eprintln!("Could not remove preview file {}: {err}", file.display());
            }
        }
    }
}

pub(super) async fn dashboard(
    url: &str,
    user: Uuid,
    token_file: Option<PathBuf>,
    computer: bool,
) -> Result<Option<TokenFile>> {
    let mut db = PgConnection::connect(url).await?;
    let mut tx = db.begin().await?;
    for (index, (severity, title)) in [
        ("success", "Application restart completed"),
        ("warning", "Application host unavailable"),
        ("info", "Scheduled maintenance finished"),
        ("error", "Application health check failed"),
    ]
    .into_iter()
    .enumerate()
    {
        sqlx::query("INSERT INTO dashboard_notifications(id,source,source_key,title,message,severity,destination) VALUES($1,'preview',$2,$3,'This is a synthetic preview notification.',$4,'applications')").bind(Uuid::now_v7()).bind(index.to_string()).bind(title).bind(severity).execute(&mut *tx).await?;
    }
    if computer {
        sqlx::query("INSERT INTO mira_switches(owner,key,enabled) VALUES($1,'computer:browser',true)").bind(user.to_string()).execute(&mut *tx).await?;
    }
    let token = if let Some(path) = token_file {
        let account = Uuid::now_v7();
        let prefix = Uuid::now_v7().to_string();
        let token = format!("hlb_{prefix}.{}", secret()?);
        sqlx::query("INSERT INTO automation_accounts(id,label,capabilities) VALUES($1,'Codex MCP demo','[\"tasks:read\",\"tasks:write\",\"calendar:read\",\"calendar:write\"]'::jsonb)").bind(account).execute(&mut *tx).await?;
        sqlx::query(
            "INSERT INTO automation_personal_owners(account_id,owner) VALUES($1,$2)",
        )
        .bind(account)
        .bind(user)
        .execute(&mut *tx)
        .await?;
        sqlx::query("INSERT INTO automation_credentials(id,account_id,prefix,digest,expires_at) VALUES($1,$2,$3,$4,now()+interval '7 days')").bind(Uuid::now_v7()).bind(account).bind(prefix).bind(hex::encode(Sha256::digest(token.as_bytes()))).execute(&mut *tx).await?;
        Some(TokenFile::write(path, &token)?)
    } else {
        None
    };
    tx.commit().await?;
    Ok(token)
}
