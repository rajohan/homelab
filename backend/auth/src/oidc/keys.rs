use crate::{config::Configuration, http::Failure, sessions::Principal};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{Duration, Utc};
use openidconnect::{
    AccessToken, AdditionalClaims, Audience, AuthenticationContextClass,
    AuthenticationMethodReference, IdToken, IdTokenClaims, IssuerUrl, JsonWebKeyId,
    Nonce, PrivateSigningKey, SigningError, StandardClaims, SubjectIdentifier,
    core::{
        CoreGenderClaim, CoreJsonWebKey, CoreJsonWebKeySet,
        CoreJweContentEncryptionAlgorithm, CoreJwsSigningAlgorithm,
    },
};
use rsa::{
    BoxedUint, PrivateKey,
    pkcs1v15::SigningKey,
    sha2::Sha256,
    signature::{SignatureEncoding, Signer},
    traits::PublicKeyParts,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Signs ID tokens with this crate's own `rsa` release. `openidconnect` brings an older
/// one whose private-key operations leak timing (RUSTSEC-2023-0071), so its signing key
/// type is not used.
struct IdTokenKey {
    key: SigningKey<Sha256>,
    public: CoreJsonWebKey,
}
impl PrivateSigningKey for IdTokenKey {
    type VerificationKey = CoreJsonWebKey;
    fn sign(
        &self,
        algorithm: &CoreJwsSigningAlgorithm,
        message: &[u8],
    ) -> Result<Vec<u8>, SigningError> {
        if *algorithm != CoreJwsSigningAlgorithm::RsaSsaPkcs1V15Sha256 {
            return Err(SigningError::UnsupportedAlg("not RS256".into()));
        }
        let signature = self.key.try_sign(message);
        Ok(signature.map_err(|_| SigningError::CryptoError)?.to_vec())
    }
    fn as_verification_key(&self) -> CoreJsonWebKey {
        self.public.clone()
    }
}

pub struct SigningKeys {
    primary: IdTokenKey,
    signing_jwk: jose_rs::jwk::Jwk,
    public: Value,
}
#[derive(Deserialize)]
struct KeySet {
    keys: Vec<PrivateJwk>,
}
#[derive(Deserialize)]
struct PrivateJwk {
    kid: String,
    kty: String,
    alg: Option<String>,
    n: String,
    e: String,
    d: String,
    p: String,
    q: String,
}
fn number(encoded: &str) -> Result<BoxedUint, Failure> {
    let bytes = URL_SAFE_NO_PAD
        .decode(encoded)
        .map_err(|_| Failure::unavailable())?;
    if bytes.is_empty() || bytes.len() > 1024 || bytes[0] == 0 {
        return Err(Failure::unavailable());
    }
    BoxedUint::from_be_slice(&bytes, (bytes.len() * 8) as u32)
        .map_err(|_| Failure::unavailable())
}

#[derive(Debug, Deserialize, Serialize)]
struct Extra {
    sid: String,
}
impl AdditionalClaims for Extra {}
type Token = IdToken<
    Extra,
    CoreGenderClaim,
    CoreJweContentEncryptionAlgorithm,
    CoreJwsSigningAlgorithm,
>;

impl SigningKeys {
    pub fn load(raw: &str) -> Result<Self, Failure> {
        let keys: KeySet =
            serde_json::from_str(raw).map_err(|_| Failure::unavailable())?;
        let mut primary = None;
        let mut public = Vec::new();
        let mut ids = std::collections::HashSet::new();
        for key in keys.keys {
            if key.kty != "RSA"
                || key.alg.as_deref().is_some_and(|a| a != "RS256")
                || key.kid.is_empty()
                || !ids.insert(key.kid.clone())
            {
                return Err(Failure::unavailable());
            }
            let private = PrivateKey::from_components(
                number(&key.n)?,
                number(&key.e)?,
                number(&key.d)?,
                vec![number(&key.p)?, number(&key.q)?],
            )
            .map_err(|_| Failure::unavailable())?;
            if private.n().bit_width() < 2048 {
                return Err(Failure::unavailable());
            }
            let part = |encoded: &str| {
                URL_SAFE_NO_PAD
                    .decode(encoded)
                    .map_err(|_| Failure::unavailable())
            };
            let signing = IdTokenKey {
                key: SigningKey::new(private),
                public: CoreJsonWebKey::new_rsa(
                    part(&key.n)?,
                    part(&key.e)?,
                    Some(JsonWebKeyId::new(key.kid)),
                ),
            };
            public.push(signing.as_verification_key());
            if primary.is_none() {
                primary = Some(signing);
            }
        }
        let first: Value =
            serde_json::from_str(raw).map_err(|_| Failure::unavailable())?;
        let signing_jwk = serde_json::from_value(first["keys"][0].clone())
            .map_err(|_| Failure::unavailable())?;
        Ok(Self {
            signing_jwk,
            primary: primary.ok_or(Failure::unavailable())?,
            public: json!(CoreJsonWebKeySet::new(public)),
        })
    }
    pub fn public(&self) -> &Value {
        &self.public
    }

    pub fn logout_token(&self, claims: &Value) -> Result<String, Failure> {
        let mut header = jose_rs::header::JoseHeader::jwt("RS256");
        header.typ = Some("logout+jwt".into());
        header.kid = self.signing_jwk.kid.clone();
        let bytes = serde_json::to_vec(claims).map_err(|_| Failure::unavailable())?;
        jose_rs::jws::compact::sign_with_jwk(&self.signing_jwk, &bytes, &header)
            .map_err(|_| Failure::unavailable())
    }
    pub fn verify_hint(&self, raw: &str) -> Result<Value, Failure> {
        let header =
            jose_rs::jws::compact::decode_header(raw).map_err(|_| Failure::proof())?;
        if header.alg != "RS256"
            || header
                .typ
                .as_deref()
                .is_some_and(|t| !t.eq_ignore_ascii_case("JWT"))
        {
            return Err(Failure::proof());
        }
        let kid = header.kid.ok_or_else(Failure::proof)?;
        let public = self.public["keys"]
            .as_array()
            .and_then(|keys| keys.iter().find(|k| k["kid"] == kid))
            .ok_or_else(Failure::proof)?;
        let key =
            serde_json::from_value(public.clone()).map_err(|_| Failure::unavailable())?;
        let verified = jose_rs::jws::compact::verify_with_jwk(&key, raw)
            .map_err(|_| Failure::proof())?;
        serde_json::from_slice(&verified).map_err(|_| Failure::proof())
    }
    pub fn sign(
        &self,
        cfg: &Configuration,
        p: &Principal,
        client: &str,
        sid: &str,
        nonce: Option<String>,
        access: &str,
    ) -> Result<String, Failure> {
        let now = Utc::now();
        let claims = IdTokenClaims::new(
            IssuerUrl::new(cfg.issuer.clone()).map_err(|_| Failure::unavailable())?,
            vec![Audience::new(client.into())],
            now + Duration::minutes(10),
            now,
            StandardClaims::new(SubjectIdentifier::new(p.user.to_string())),
            Extra {
                sid: sid.to_owned(),
            },
        )
        .set_nonce(nonce.map(Nonce::new))
        .set_auth_time(Some(p.password_at))
        .set_auth_context_ref(Some(AuthenticationContextClass::new(
            if p.mfa_at.is_some() {
                "urn:homelab:2fa"
            } else {
                "urn:homelab:password"
            }
            .into(),
        )))
        .set_auth_method_refs(Some(
            if p.mfa_at.is_some() {
                vec!["pwd", "mfa"]
            } else {
                vec!["pwd"]
            }
            .into_iter()
            .map(|m| AuthenticationMethodReference::new(m.to_string()))
            .collect(),
        ));
        Token::new(
            claims,
            &self.primary,
            CoreJwsSigningAlgorithm::RsaSsaPkcs1V15Sha256,
            Some(&AccessToken::new(access.to_owned())),
            None,
        )
        .map(|t| t.to_string())
        .map_err(|_| Failure::unavailable())
    }
}
