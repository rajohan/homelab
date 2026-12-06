use axum::http::HeaderMap;
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::Utc;
use jose_rs::{
    algorithm::{JweAlgorithm, JweEncryption},
    jwe::compact::{self, JweDecryptOptions},
};
use openidconnect::{
    AuthType, AuthorizationCode, ClientId, ClientSecret, CsrfToken, EndpointMaybeSet,
    EndpointNotSet, EndpointSet, IssuerUrl, Nonce, OAuth2TokenResponse,
    PkceCodeChallenge, PkceCodeVerifier, RedirectUrl, Scope, TokenResponse,
    core::{CoreAuthenticationFlow, CoreClient, CoreProviderMetadata},
    reqwest,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{env, time::Duration};
use subtle::ConstantTimeEq;
use url::Url;

type Client = CoreClient<
    EndpointSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointMaybeSet,
    EndpointMaybeSet,
>;
type Result<T> = std::result::Result<T, super::Failure>;

pub struct Identity {
    pub http: reqwest::Client,
    pub issuer: Url,
    pub origin: Url,
    client_id: String,
    secret: String,
    key: [u8; 32],
    basic: bool,
    pub development: bool,
}

#[derive(Deserialize, Serialize)]
struct Login {
    state: String,
    verifier: String,
    nonce: String,
    #[serde(rename = "returnTo")]
    return_to: String,
}
pub struct Session {
    pub token: String,
    pub login: [u8; 32],
    pub expires_at: i64,
}
fn required(name: &str) -> Result<String> {
    env::var(name).map_err(|_| super::Failure::configuration())
}
pub(super) fn origin(value: String, dev: bool) -> Result<Url> {
    let url = Url::parse(&value).map_err(|_| super::Failure::configuration())?;
    let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if (url.scheme() != "https" && !(dev && loopback && url.scheme() == "http"))
        || url.host().is_none()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
        || url.password().is_some()
        || !url.username().is_empty()
    {
        return Err(super::Failure::configuration());
    }
    Ok(url)
}
impl Identity {
    pub fn load(development: bool) -> Result<Self> {
        let key = STANDARD
            .decode(required("HOMELAB_DASHBOARD_SESSION_KEY")?)
            .ok()
            .and_then(|k| k.try_into().ok())
            .ok_or_else(super::Failure::configuration)?;
        let mode = env::var("HOMELAB_DASHBOARD_OIDC_AUTH_METHOD")
            .unwrap_or_else(|_| "client_secret_post".into());
        if !matches!(mode.as_str(), "client_secret_post" | "client_secret_basic") {
            return Err(super::Failure::configuration());
        }
        Ok(Self {
            http: crate::ops::http::client()
                .map_err(|_| super::Failure::configuration())?
                .clone(),
            issuer: origin(required("HOMELAB_DASHBOARD_AUTH_ISSUER")?, development)?,
            origin: origin(required("HOMELAB_DASHBOARD_ORIGIN")?, development)?,
            key,
            client_id: required("HOMELAB_DASHBOARD_OIDC_CLIENT_ID")?,
            secret: required("HOMELAB_DASHBOARD_OIDC_CLIENT_SECRET")?,
            basic: mode == "client_secret_basic",
            development,
        })
    }
    async fn client(&self) -> Result<Client> {
        let issuer = IssuerUrl::new(self.issuer.origin().ascii_serialization())
            .map_err(|_| super::Failure::configuration())?;
        let meta = CoreProviderMetadata::discover_async(issuer, &self.http)
            .await
            .map_err(|_| super::Failure::unavailable())?;
        let redirect = RedirectUrl::new(format!(
            "{}/auth/callback",
            self.origin.origin().ascii_serialization()
        ))
        .map_err(|_| super::Failure::configuration())?;
        Ok(CoreClient::from_provider_metadata(
            meta,
            ClientId::new(self.client_id.clone()),
            Some(ClientSecret::new(self.secret.clone())),
        )
        .set_auth_type(if self.basic {
            AuthType::BasicAuth
        } else {
            AuthType::RequestBody
        })
        .set_redirect_uri(redirect))
    }
    fn seal(&self, purpose: &str, mut claims: Value, ttl: i64) -> Result<String> {
        let now = Utc::now().timestamp();
        claims["iss"] = json!("homelab-dashboard");
        claims["aud"] = json!(format!(
            "{}:{purpose}",
            self.origin.origin().ascii_serialization()
        ));
        claims["iat"] = json!(now);
        claims["exp"] = json!(now + ttl);
        compact::encrypt(
            &self.key,
            &serde_json::to_vec(&claims).map_err(|_| super::Failure::configuration())?,
            JweAlgorithm::Dir,
            JweEncryption::A256GCM,
        )
        .map_err(|_| super::Failure::configuration())
    }
    fn open(&self, cookie: &str, purpose: &str) -> Result<Value> {
        if cookie.len() > 8192 {
            return Err(super::Failure::login());
        }
        let policy =
            JweDecryptOptions::new(vec![JweAlgorithm::Dir], vec![JweEncryption::A256GCM])
                .with_max_plaintext(4096);
        let bytes = compact::decrypt_with_options(&self.key, cookie, &policy)
            .map_err(|_| super::Failure::login())?;
        let claims: Value =
            serde_json::from_slice(&bytes).map_err(|_| super::Failure::login())?;
        if claims["iss"] != "homelab-dashboard"
            || claims["aud"]
                != format!("{}:{purpose}", self.origin.origin().ascii_serialization())
            || claims["exp"]
                .as_i64()
                .is_none_or(|v| v <= Utc::now().timestamp())
        {
            return Err(super::Failure::login());
        }
        Ok(claims)
    }
    fn name(&self, purpose: &str) -> String {
        let id = if purpose == "login" {
            "login"
        } else {
            "dashboard"
        };
        format!(
            "{}homelab_{id}",
            if self.development { "" } else { "__Host-" }
        )
    }
    fn cookie<'a>(&self, headers: &'a HeaderMap, purpose: &str) -> Result<&'a str> {
        let prefix = format!("{}=", self.name(purpose));
        let mut values = headers
            .get_all("cookie")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|s| s.split(';'))
            .filter_map(|v| v.trim().strip_prefix(&prefix));
        let cookie = values.next().ok_or_else(super::Failure::login)?;
        if values.next().is_some() {
            return Err(super::Failure::login());
        }
        Ok(cookie)
    }
    pub fn set_cookie(&self, purpose: &str, value: &str, ttl: i64) -> String {
        format!(
            "{}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={ttl}{}",
            self.name(purpose),
            if self.development { "" } else { "; Secure" }
        )
    }
    pub fn session(&self, headers: &HeaderMap) -> Result<Session> {
        use sha2::{Digest, Sha256};
        let sealed = self.cookie(headers, "session")?;
        let claims = self.open(sealed, "session")?;
        let token = claims["accessToken"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(super::Failure::login)?;
        Ok(Session {
            token: token.to_string(),
            login: Sha256::digest(sealed.as_bytes()).into(),
            expires_at: claims["exp"].as_i64().ok_or_else(super::Failure::login)?,
        })
    }
    pub async fn begin(&self, return_to: Option<&str>) -> Result<(String, String)> {
        let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
        let client = self.client().await?;
        let (url, state, nonce) = client
            .authorize_url(
                CoreAuthenticationFlow::AuthorizationCode,
                CsrfToken::new_random,
                Nonce::new_random,
            )
            .add_scopes(
                ["profile", "email", "groups", "account"].map(|s| Scope::new(s.into())),
            )
            .set_pkce_challenge(challenge)
            .url();
        let login = json!({"state":state.secret(),"verifier":verifier.secret(),"nonce":nonce.secret(),"returnTo":safe_return(return_to)});
        Ok((
            url.to_string(),
            self.set_cookie("login", &self.seal("login", login, 600)?, 600),
        ))
    }
    pub async fn callback(
        &self,
        headers: &HeaderMap,
        query: &str,
    ) -> Result<(String, Vec<String>)> {
        let flow: Login =
            serde_json::from_value(self.open(self.cookie(headers, "login")?, "login")?)
                .map_err(|_| super::Failure::login())?;
        let args: Vec<_> = url::form_urlencoded::parse(query.as_bytes()).collect();
        let one = |k: &str| {
            let mut items = args.iter().filter(|(key, _)| key == k);
            let (_, v) = items.next()?;
            if items.next().is_some() {
                None
            } else {
                Some(v.to_string())
            }
        };
        let state = one("state").ok_or_else(super::Failure::login)?;
        if !bool::from(flow.state.as_bytes().ct_eq(state.as_bytes())) {
            return Err(super::Failure::login());
        }
        let location = safe_return(Some(&flow.return_to));
        let clear = self.set_cookie("login", "", 0);
        if one("error").as_deref() == Some("access_denied") {
            let q = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("returnTo", &location)
                .finish();
            return Ok((format!("/auth/declined?{q}"), vec![clear]));
        }
        let client = self.client().await?;
        let response = client
            .exchange_code(AuthorizationCode::new(
                one("code").ok_or_else(super::Failure::login)?,
            ))
            .map_err(|_| super::Failure::configuration())?
            .set_pkce_verifier(PkceCodeVerifier::new(flow.verifier))
            .request_async(&self.http)
            .await
            .map_err(|_| super::Failure::login())?;
        let id = response.id_token().ok_or_else(super::Failure::login)?;
        let claims = id
            .claims(&client.id_token_verifier(), &Nonce::new(flow.nonce))
            .map_err(|_| super::Failure::login())?;
        if claims.subject().as_str().is_empty() {
            return Err(super::Failure::login());
        }
        let ttl = i64::try_from(
            response
                .expires_in()
                .unwrap_or(Duration::from_secs(600))
                .as_secs(),
        )
        .map_err(|_| super::Failure::login())?;
        let sealed = self.seal(
            "session",
            json!({"accessToken":response.access_token().secret()}),
            ttl,
        )?;
        Ok((
            location,
            vec![self.set_cookie("session", &sealed, ttl), clear],
        ))
    }
}

fn safe_return(raw: Option<&str>) -> String {
    let Some(value) = raw else {
        return "/settings".into();
    };
    if value.len() > 1024
        || !value.starts_with('/')
        || value.starts_with("//")
        || value.starts_with("/auth/")
        || value.starts_with("/login")
        || value.contains(['\\', '\r', '\n'])
    {
        return "/settings".into();
    }
    // Resolve dot segments before allowing an internal post-login redirect.
    let base = Url::parse("https://dashboard.invalid/").expect("static origin");
    let Ok(dest) = base.join(value) else {
        return "/settings".into();
    };
    if dest.origin() != base.origin()
        || dest.path().starts_with("/auth/")
        || dest.path().starts_with("/login")
        || dest.path().starts_with("//")
    {
        return "/settings".into();
    }
    let start = url::Position::BeforePath;
    let path = &dest[start..];
    if path.len() > 1024 {
        "/settings".into()
    } else {
        path.to_string()
    }
}
