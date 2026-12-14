use crate::http::Failure;
use aes_gcm::{
    Aes256Gcm, KeyInit,
    aead::{Aead, Payload},
};
use argon2::{
    Algorithm, Argon2, Params, PasswordHash, PasswordHasher, PasswordVerifier, Version,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

pub fn random<const N: usize>() -> Result<[u8; N], Failure> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|_| Failure::unavailable())?;
    Ok(bytes)
}
pub fn token() -> Result<String, Failure> {
    Ok(B64.encode(random::<32>()?))
}
/// Check the wire format of the 32-byte URL-safe values produced by token().
pub fn valid_token(token: &str) -> bool {
    token.len() == 43
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

pub fn digest(value: &str) -> String {
    hex::encode(Sha256::digest(value.as_bytes()))
}

pub fn hash(password: &str) -> Result<String, Failure> {
    let argon = Argon2::new(
        Algorithm::Argon2id,
        Version::V0x13,
        Params::new(65_536, 3, 1, None).map_err(|_| Failure::unavailable())?,
    );
    Ok(argon
        .hash_password_with_salt(password.as_bytes(), &random::<16>()?)
        .map_err(|_| Failure::unavailable())?
        .to_string())
}
pub fn verify_password(password: &str, encoded: &str) -> Result<bool, Failure> {
    let parsed = PasswordHash::new(encoded).map_err(|_| Failure::unavailable())?;
    Ok(Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok())
}

pub fn open<T: DeserializeOwned>(
    key: &[u8; 32],
    purpose: &str,
    envelope: &str,
) -> Result<T, Failure> {
    let mut parts = envelope.split('.');
    if parts.next() != Some("v1") {
        return Err(Failure::unavailable());
    }
    let mut part = || {
        B64.decode(parts.next().ok_or(Failure::unavailable())?)
            .map_err(|_| Failure::unavailable())
    };
    let nonce: [u8; 12] = part()?.try_into().map_err(|_| Failure::unavailable())?;
    let tag = part()?;
    let mut ciphertext = part()?;
    if parts.next().is_some() || tag.len() != 16 {
        return Err(Failure::unavailable());
    }
    ciphertext.extend(tag);
    let plain = Aes256Gcm::new(key.into())
        .decrypt(
            (&nonce).into(),
            Payload {
                msg: &ciphertext,
                aad: purpose.as_bytes(),
            },
        )
        .map_err(|_| Failure::unavailable())?;
    serde_json::from_slice(&plain).map_err(|_| Failure::unavailable())
}
pub fn seal<T: Serialize>(
    key: &[u8; 32],
    purpose: &str,
    data: &T,
) -> Result<String, Failure> {
    let plain = serde_json::to_vec(data).map_err(|_| Failure::unavailable())?;
    let nonce = random::<12>()?;
    let encoded = Aes256Gcm::new(key.into())
        .encrypt(
            (&nonce).into(),
            Payload {
                msg: &plain,
                aad: purpose.as_bytes(),
            },
        )
        .map_err(|_| Failure::unavailable())?;
    let (ciphertext, tag) = encoded.split_at(encoded.len() - 16);
    Ok(format!(
        "v1.{}.{}.{}",
        B64.encode(nonce),
        B64.encode(tag),
        B64.encode(ciphertext)
    ))
}
