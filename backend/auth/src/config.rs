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

/// The setting that keeps Auth from starting, and what it must be. It never holds the
/// value, which may be a secret, so it is safe to log. A requirement is fixed text; its
/// only numbers are bounds, which other session lifetimes may set, and the position of
/// a relying party.
#[derive(Debug)]
pub struct Invalid {
    setting: &'static str,
    requirement: String,
}

impl Invalid {
    fn new(setting: &'static str, requirement: impl Into<String>) -> Self {
        Self {
            setting,
            requirement: requirement.into(),
        }
    }
}

impl std::fmt::Display for Invalid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.setting, self.requirement)
    }
}

impl std::error::Error for Invalid {}

fn required(name: &'static str) -> Result<String, Invalid> {
    env::var(name).map_err(|e| {
        Invalid::new(
            name,
            match e {
                env::VarError::NotPresent => "is not set",
                env::VarError::NotUnicode(_) => "is not valid UTF-8",
            },
        )
    })
}

fn number(
    name: &'static str,
    default: i32,
    min: i32,
    max: i32,
    unit: &str,
) -> Result<i32, Invalid> {
    let value = env::var(name).unwrap_or_else(|_| default.to_string());
    value
        .parse()
        .ok()
        .filter(|v| {
            !value.starts_with('0')
                && value.bytes().all(|c| c.is_ascii_digit())
                && (min..=max).contains(v)
        })
        .ok_or_else(|| {
            Invalid::new(
                name,
                format!("must be a whole number between {min} and {max}{unit}"),
            )
        })
}

fn seconds(name: &'static str, default: i32, min: i32, max: i32) -> Result<i32, Invalid> {
    number(name, default, min, max, " seconds")
}

fn origin(name: &'static str, development: bool) -> Result<String, Invalid> {
    let invalid = || {
        Invalid::new(
            name,
            if development {
                "must be an http or https origin on localhost, 127.0.0.1 or [::1], without a path, query or credentials"
            } else {
                "must be an https origin without a path, query or credentials"
            },
        )
    };
    let url = Url::parse(&required(name)?).map_err(|_| invalid())?;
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
        return Err(invalid());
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

    /// Reads the configuration from the environment. An error names the first setting
    /// that keeps Auth from starting and never its value.
    pub fn load() -> Result<Self, Invalid> {
        const DATABASE: &str = "HOMELAB_AUTH_DATABASE_URL";
        const RP_ID: &str = "HOMELAB_AUTH_RP_ID";
        const JWKS: &str = "HOMELAB_AUTH_JWKS";
        const POLICY: &str = "HOMELAB_AUTH_POLICY_FILE";
        const UI: &str = "HOMELAB_SIGNIN_WEB_DIST";
        const DEVELOPMENT_MAIL: &str = "HOMELAB_AUTH_DEVELOPMENT_MAIL_ORIGIN";
        const FROM: &str = "HOMELAB_AUTH_EMAIL_FROM";
        const RESEND: &str = "HOMELAB_AUTH_RESEND_API_KEY";
        const ENCRYPTION: &str = "HOMELAB_AUTH_ENCRYPTION_KEY";
        const PROXY: &str = "HOMELAB_AUTH_PROXY_KEY";
        const CLIENTS: &str = "HOMELAB_AUTH_CLIENTS";
        const DASHBOARD_CLIENT: &str = "HOMELAB_AUTH_DASHBOARD_CLIENT_ID";
        let host: IpAddr = env::var("HOMELAB_AUTH_HOST")
            .unwrap_or_else(|_| "127.0.0.1".into())
            .parse()
            .map_err(|_| Invalid::new("HOMELAB_AUTH_HOST", "must be an IP address"))?;
        let port = number("HOMELAB_AUTH_PORT", 3101, 1, 65535, "")? as u16;
        let database: PgConnectOptions = required(DATABASE)?
            .parse()
            .map_err(|_| Invalid::new(DATABASE, "must be a PostgreSQL connection URL"))?;
        let development = env::var("HOMELAB_AUTH_DEVELOPMENT").as_deref() == Ok("true");
        if development
            && (!host.is_loopback()
                || !matches!(database.get_host(), "127.0.0.1" | "localhost" | "::1")
                || database.get_database() != Some("homelab_auth_dev")
                || env::var("NODE_ENV").as_deref() == Ok("production"))
        {
            return Err(Invalid::new(
                "HOMELAB_AUTH_DEVELOPMENT",
                "requires a loopback host and the loopback homelab_auth_dev database, without NODE_ENV=production",
            ));
        }
        let issuer = origin("HOMELAB_AUTH_ISSUER", development)?;
        let dashboard = origin("HOMELAB_AUTH_DASHBOARD_ORIGIN", development)?;
        let rp_id = required(RP_ID)?;
        if !(development && rp_id == "localhost")
            && (rp_id.parse::<IpAddr>().is_ok() || psl::domain_str(&rp_id).is_none())
        {
            return Err(Invalid::new(RP_ID, "must be a registrable domain name"));
        }
        let covered = |raw: &str| {
            Url::parse(raw).is_ok_and(|approved| {
                approved.host_str().is_some_and(|name| {
                    name == rp_id
                        || name.strip_suffix(&rp_id).is_some_and(|s| s.ends_with('.'))
                })
            })
        };
        if !covered(&issuer) || !covered(&dashboard) {
            return Err(Invalid::new(
                RP_ID,
                "must be the domain of HOMELAB_AUTH_ISSUER and HOMELAB_AUTH_DASHBOARD_ORIGIN or a parent domain of both",
            ));
        }
        let policy_file = env::var_os(POLICY).map(std::path::PathBuf::from);
        let signing = env::var(JWKS)
            .ok()
            .map(|s| crate::oidc::SigningKeys::load(&s))
            .transpose()
            .map_err(|_| {
                Invalid::new(
                    JWKS,
                    "must be a JSON Web Key Set of one or more private RS256 keys of at least 2048 bits with unique key IDs",
                )
            })?;
        if !development {
            let production = |name| Invalid::new(name, "is required in production");
            if !matches!(
                database.get_ssl_mode(),
                sqlx::postgres::PgSslMode::VerifyFull
            ) {
                return Err(Invalid::new(
                    DATABASE,
                    "must use sslmode=verify-full in production",
                ));
            }
            if signing.is_none() {
                return Err(production(JWKS));
            }
            if policy_file.is_none() {
                return Err(production(POLICY));
            }
            if env::var_os(UI).is_none() {
                return Err(production(UI));
            }
            if env::var_os(DEVELOPMENT_MAIL).is_some() {
                return Err(Invalid::new(
                    DEVELOPMENT_MAIL,
                    "must not be set in production",
                ));
            }
        }
        let mail = if development {
            match env::var_os(DEVELOPMENT_MAIL) {
                Some(_) => MailDelivery::Local(origin(DEVELOPMENT_MAIL, true)?),
                None => MailDelivery::Disabled,
            }
        } else {
            let sender = || {
                Invalid::new(
                    FROM,
                    "must be an email address or Name <address>, at most 320 characters",
                )
            };
            let from = required(FROM)?;
            let address = if let Some((name, address)) = from.split_once(" <") {
                if name.trim().is_empty()
                    || !name
                        .chars()
                        .all(|c| c.is_alphanumeric() || " ._'’-".contains(c))
                {
                    return Err(sender());
                }
                address.strip_suffix('>').ok_or_else(sender)?
            } else {
                &from
            };
            if from.len() > 320 || crate::email::address(address.to_owned()).is_err() {
                return Err(sender());
            }
            let key = required(RESEND)?;
            if key.trim().is_empty() {
                return Err(Invalid::new(RESEND, "must not be empty"));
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
        let encryption_key: [u8; 32] = STANDARD
            .decode(required(ENCRYPTION)?)
            .ok()
            .and_then(|key| key.try_into().ok())
            .ok_or_else(|| {
                Invalid::new(ENCRYPTION, "must be 32 bytes in standard base64")
            })?;
        let proxy_key = required(PROXY)?;
        if proxy_key.len() < 43 {
            return Err(Invalid::new(PROXY, "must be at least 43 characters"));
        }
        let clients: Vec<Client> =
            serde_json::from_str(&required(CLIENTS)?).map_err(|_| {
                Invalid::new(CLIENTS, "must be a JSON array of relying parties")
            })?;
        let dashboard_client = required(DASHBOARD_CLIENT)?;
        let mut ids = std::collections::HashSet::new();
        for (position, client) in (1..).zip(&clients) {
            if client.client_id.is_empty()
                || !(32..=512).contains(&client.client_secret.len())
                || client.client_name.is_empty()
                || client.backchannel_logout_uri.is_some()
                    != client.backchannel_logout_session_required
                || !ids.insert(&client.client_id)
                || client.groups.is_empty()
                || client.redirect_uris.is_empty()
            {
                return Err(Invalid::new(
                    CLIENTS,
                    format!(
                        "relying party {position} needs a unique client_id, a client_secret of 32 to 512 characters, a client_name, groups and redirect_uris, and backchannel_logout_session_required exactly when it has a backchannel_logout_uri"
                    ),
                ));
            }
            for uri in client
                .redirect_uris
                .iter()
                .chain(&client.post_logout_redirect_uris)
                .chain(client.backchannel_logout_uri.iter())
            {
                let valid = Url::parse(uri).is_ok_and(|uri| {
                    (uri.scheme() == "https"
                        || (development
                            && uri.scheme() == "http"
                            && matches!(
                                uri.host_str(),
                                Some("localhost" | "127.0.0.1" | "[::1]")
                            )))
                        && uri.fragment().is_none()
                        && uri.username().is_empty()
                        && uri.password().is_none()
                });
                if !valid {
                    return Err(Invalid::new(
                        CLIENTS,
                        format!(
                            "relying party {position} has a URL that is not https, or that has a fragment or credentials"
                        ),
                    ));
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
            return Err(Invalid::new(
                DASHBOARD_CLIENT,
                "must name a relying party in HOMELAB_AUTH_CLIENTS that redirects to /auth/callback on HOMELAB_AUTH_DASHBOARD_ORIGIN",
            ));
        }
        Ok(Self {
            development,
            routes: crate::forward::Policy::load(policy_file).map_err(|_| {
                Invalid::new(
                    POLICY,
                    "must name a readable access policy of at most 256 KiB with valid routes",
                )
            })?,
            signing,
            ui_dir: env::var_os(UI).map(std::path::PathBuf::from),
            mail,
            bind: SocketAddr::new(host, port),
            database,
            issuer,
            rp_id,
            dashboard,
            encryption_key,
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
