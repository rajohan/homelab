use base64::{Engine, engine::general_purpose::STANDARD};
use sqlx::postgres::PgConnectOptions;
use std::{
    env,
    net::{IpAddr, SocketAddr},
};
use url::Url;

pub struct Configuration {
    pub development: bool,
    pub routes: crate::forward::Policy,
    pub bind: SocketAddr,
    pub database: PgConnectOptions,
    pub issuer: String,
    pub dashboard: String,
    pub rp_id: String,
    pub encryption_key: [u8; 32],
    pub proxy_key: String,
    pub dashboard_client: String,
    pub clients: Vec<Client>,
    pub policy: SessionPolicy,
    pub signing: Option<crate::oidc::SigningKeys>,
    pub ui_dir: Option<std::path::PathBuf>,
    pub mail: MailDelivery,
}

pub enum MailDelivery {
    Disabled,
    Local(String),
    Resend { key: String, from: String },
}
#[derive(serde::Deserialize)]
pub struct Client {
    pub client_id: String,
    pub client_secret: String,
    pub client_name: String,
    pub token_endpoint_auth_method: ClientAuth,
    #[serde(default = "admin_group")]
    pub groups: Vec<String>,
    pub redirect_uris: Vec<String>,
    #[serde(default)]
    pub post_logout_redirect_uris: Vec<String>,
    pub backchannel_logout_uri: Option<String>,
    #[serde(default)]
    pub backchannel_logout_session_required: bool,
}
#[derive(serde::Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ClientAuth {
    ClientSecretBasic,
    ClientSecretPost,
}

fn admin_group() -> Vec<String> {
    vec![String::from("admins")]
}

pub struct SessionPolicy {
    pub maximum: i32,
    pub idle: i32,
    pub step_up: i32,
    pub remembered_maximum: i32,
    pub remembered_idle: i32,
}

fn seconds(
    name: &str,
    default: i32,
    min: i32,
    max: i32,
) -> Result<i32, Box<dyn std::error::Error>> {
    let value = env::var(name).unwrap_or_else(|_| default.to_string());
    if value.starts_with('0') || !value.bytes().all(|c| c.is_ascii_digit()) {
        return Err(format!("Invalid {name}").into());
    }
    let value: i32 = value.parse()?;
    if !(min..=max).contains(&value) {
        return Err(format!("Invalid {name}").into());
    }
    Ok(value)
}

fn origin(name: &str, development: bool) -> Result<String, Box<dyn std::error::Error>> {
    let url = Url::parse(&env::var(name)?)?;
    if !matches!(url.scheme(), "http" | "https")
        || (development
            && !matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
        || (!development && url.scheme() != "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(format!("Invalid identity origin for {name}").into());
    }
    Ok(url.origin().ascii_serialization())
}

impl Configuration {
    pub fn cookie_name(&self, interaction: bool) -> &'static str {
        match (self.development, interaction) {
            (true, false) => "homelab_auth",
            (false, false) => "__Host-homelab_auth",
            (true, true) => "homelab_oidc_interaction",
            (false, true) => "__Host-homelab_oidc_interaction",
        }
    }

    pub fn cookie(&self, interaction: bool, value: &str, age: i32) -> String {
        let name = self.cookie_name(interaction);
        let secure = if self.development { "" } else { "; Secure" };
        format!("{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={age}{secure}")
    }

    pub fn load() -> Result<Self, Box<dyn std::error::Error>> {
        let host: IpAddr = env::var("HOMELAB_AUTH_HOST")
            .unwrap_or_else(|_| "127.0.0.1".into())
            .parse()?;
        let port = seconds("HOMELAB_AUTH_PORT", 3101, 1, 65535)? as u16;
        let database: PgConnectOptions =
            env::var("HOMELAB_AUTH_DATABASE_URL")?.parse()?;
        let development = env::var("HOMELAB_AUTH_DEVELOPMENT").as_deref() == Ok("true");
        if development
            && (!host.is_loopback()
                || !matches!(database.get_host(), "127.0.0.1" | "localhost" | "::1")
                || database.get_database() != Some("homelab_auth_dev")
                || env::var("NODE_ENV").as_deref() == Ok("production"))
        {
            return Err(
                "Rust identity qualification requires a loopback development database"
                    .into(),
            );
        }
        let issuer = origin("HOMELAB_AUTH_ISSUER", development)?;
        let dashboard = origin("HOMELAB_AUTH_DASHBOARD_ORIGIN", development)?;
        let rp_id = env::var("HOMELAB_AUTH_RP_ID")?;
        if !(development && rp_id == "localhost")
            && (rp_id.parse::<IpAddr>().is_ok() || psl::domain_str(&rp_id).is_none())
        {
            return Err("Invalid WebAuthn relying-party domain".into());
        }
        for raw in [&issuer, &dashboard] {
            let approved = Url::parse(raw)?;
            if !approved.host_str().is_some_and(|name| {
                name == rp_id
                    || name.strip_suffix(&rp_id).is_some_and(|s| s.ends_with('.'))
            }) {
                return Err(
                    "Relying-party domain does not cover the two approved origins".into(),
                );
            }
        }
        let policy_file =
            env::var_os("HOMELAB_AUTH_POLICY_FILE").map(std::path::PathBuf::from);
        let signing = env::var("HOMELAB_AUTH_JWKS")
            .ok()
            .map(|s| crate::oidc::SigningKeys::load(&s))
            .transpose()?;
        if !development
            && (!matches!(
                database.get_ssl_mode(),
                sqlx::postgres::PgSslMode::VerifyFull
            ) || signing.is_none()
                || policy_file.is_none()
                || env::var_os("HOMELAB_AUTH_UI_DIR").is_none()
                || env::var_os("HOMELAB_AUTH_DEVELOPMENT_MAIL_ORIGIN").is_some())
        {
            return Err("Production identity requires a verified TLS database, signing keys, UI assets and the access policy".into());
        }
        let mail = if development {
            match env::var_os("HOMELAB_AUTH_DEVELOPMENT_MAIL_ORIGIN") {
                Some(_) => MailDelivery::Local(origin(
                    "HOMELAB_AUTH_DEVELOPMENT_MAIL_ORIGIN",
                    true,
                )?),
                None => MailDelivery::Disabled,
            }
        } else {
            let from = env::var("HOMELAB_AUTH_EMAIL_FROM")?;
            let sender = if let Some((name, address)) = from.split_once(" <") {
                if name.trim().is_empty()
                    || !name
                        .chars()
                        .all(|c| c.is_alphanumeric() || " ._'’-".contains(c))
                {
                    return Err("Invalid sender".into());
                }
                address.strip_suffix('>').ok_or("Invalid sender")?
            } else {
                &from
            };
            if from.len() > 320 || crate::email::address(sender.to_owned()).is_err() {
                return Err("Invalid sender".into());
            }
            let key = env::var("HOMELAB_AUTH_RESEND_API_KEY")?;
            if key.trim().is_empty() {
                return Err("Configure email delivery".into());
            }
            MailDelivery::Resend { from, key }
        };
        let maximum =
            seconds("HOMELAB_AUTH_SESSION_MAX_AGE_SECONDS", 43200, 60, 2_592_000)?;
        let idle = seconds(
            "HOMELAB_AUTH_SESSION_IDLE_TIMEOUT_SECONDS",
            3600,
            60,
            maximum,
        )?;
        let remembered_maximum = seconds(
            "HOMELAB_AUTH_REMEMBER_MAX_AGE_SECONDS",
            2_592_000,
            maximum,
            2_592_000,
        )?;
        let key = STANDARD.decode(env::var("HOMELAB_AUTH_ENCRYPTION_KEY")?)?;
        let proxy_key = env::var("HOMELAB_AUTH_PROXY_KEY")?;
        if proxy_key.len() < 43 {
            return Err("The proxy credential is too short".into());
        }
        let clients: Vec<Client> =
            serde_json::from_str(&env::var("HOMELAB_AUTH_CLIENTS")?)?;
        let dashboard_client = env::var("HOMELAB_AUTH_DASHBOARD_CLIENT_ID")?;
        let mut ids = std::collections::HashSet::new();
        for client in &clients {
            if client.client_id.is_empty()
                || !(32..=512).contains(&client.client_secret.len())
                || client.client_name.is_empty()
                || client.backchannel_logout_uri.is_some()
                    != client.backchannel_logout_session_required
                || !ids.insert(&client.client_id)
                || client.groups.is_empty()
                || client.redirect_uris.is_empty()
            {
                return Err("Invalid relying party configuration".into());
            }
            for uri in client
                .redirect_uris
                .iter()
                .chain(&client.post_logout_redirect_uris)
                .chain(client.backchannel_logout_uri.iter())
            {
                let uri = Url::parse(uri)?;
                if !(uri.scheme() == "https"
                    || (development
                        && uri.scheme() == "http"
                        && matches!(
                            uri.host_str(),
                            Some("localhost" | "127.0.0.1" | "[::1]")
                        )))
                    || uri.fragment().is_some()
                    || !uri.username().is_empty()
                    || uri.password().is_some()
                {
                    return Err("Invalid relying party URL".into());
                }
            }
        }
        if !ids.contains(&dashboard_client)
            || !clients.iter().any(|c| {
                c.client_id == dashboard_client
                    && c.redirect_uris
                        .contains(&format!("{dashboard}/auth/callback"))
            })
        {
            return Err("Register the dashboard relying party".into());
        }
        Ok(Self {
            development,
            routes: crate::forward::Policy::load(policy_file)?,
            signing,
            ui_dir: env::var_os("HOMELAB_AUTH_UI_DIR").map(std::path::PathBuf::from),
            mail,
            bind: SocketAddr::new(host, port),
            database,
            issuer,
            rp_id,
            dashboard,
            encryption_key: key
                .try_into()
                .map_err(|_| "Expected a 32-byte auth encryption key")?,
            proxy_key,
            dashboard_client,
            clients,
            policy: SessionPolicy {
                maximum,
                idle,
                step_up: seconds(
                    "HOMELAB_AUTH_STEP_UP_MAX_AGE_SECONDS",
                    300,
                    30,
                    idle.min(3600),
                )?,
                remembered_maximum,
                remembered_idle: seconds(
                    "HOMELAB_AUTH_REMEMBER_IDLE_TIMEOUT_SECONDS",
                    604800,
                    idle,
                    remembered_maximum,
                )?,
            },
        })
    }
}
