//! A credential is bound to one HTTPS origin. Connections can be pooled
//! across calls to that origin without sharing MCP authorization or sessions.
use reqwest_mcp::{Client, Url, redirect::Policy};
use rmcp::{
    RoleClient, ServiceExt,
    model::{CallToolRequestParams, ClientConfig, Implementation},
    service::RunningService,
    transport::{
        StreamableHttpClientTransport,
        streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use serde_json::Value;
use std::{fmt, sync::Arc, time::Duration};
use tokio::sync::OnceCell;

#[derive(Debug)]
pub enum Failure {
    Configuration,
    Connection,
    InvalidInput,
    Rejected { status: u16, message: String },
    Unconfirmed,
}
impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Configuration => {
                f.write_str("A dashboard credential and HTTPS origin are required.")
            }
            Self::Connection => {
                f.write_str("The dashboard MCP session could not be opened.")
            }
            Self::InvalidInput => {
                f.write_str("Dashboard tool arguments must be an object.")
            }
            Self::Rejected { message, .. } => f.write_str(message),
            Self::Unconfirmed => {
                f.write_str("The dashboard did not confirm this operation.")
            }
        }
    }
}
impl std::error::Error for Failure {}

type Session = RunningService<RoleClient, ClientConfig>;
#[derive(Clone)]
pub struct Endpoint {
    uri: Arc<Url>,
    transport: Arc<OnceCell<Client>>,
}
struct Binding {
    endpoint: Endpoint,
    credential: String,
    session: OnceCell<Session>,
}
#[derive(Clone)]
pub struct Dashboard(Arc<Binding>);
impl Endpoint {
    pub fn new(origin: &str) -> Result<Self, Failure> {
        let mut uri = Url::parse(origin).map_err(|_| Failure::Configuration)?;
        let canonical = uri.origin().ascii_serialization();
        if uri.scheme() != "https"
            || uri.host().is_none()
            || !(origin == canonical
                || origin.strip_suffix('/') == Some(canonical.as_str()))
        {
            return Err(Failure::Configuration);
        }
        uri.set_path("/mcp");
        Ok(Self {
            uri: Arc::new(uri),
            transport: Arc::new(OnceCell::new()),
        })
    }

    pub fn bind(&self, credential: String) -> Result<Dashboard, Failure> {
        if credential.is_empty()
            || credential.len() > 512
            || !credential.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(Failure::Configuration);
        }
        Ok(Dashboard(Arc::new(Binding {
            endpoint: self.clone(),
            credential,
            session: OnceCell::new(),
        })))
    }
}
impl Dashboard {
    pub fn new(origin: &str, credential: String) -> Result<Self, Failure> {
        Endpoint::new(origin)?.bind(credential)
    }
    async fn session(&self) -> Result<&Session, Failure> {
        self.0
            .session
            .get_or_try_init(|| async {
                let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
                let http = self
                    .0
                    .endpoint
                    .transport
                    .get_or_try_init(|| async {
                        Client::builder()
                            .https_only(true)
                            .no_proxy()
                            .redirect(Policy::none())
                            .timeout(Duration::from_secs(25))
                            .build()
                            .map_err(|_| Failure::Connection)
                    })
                    .await?
                    .clone();
                let config = StreamableHttpClientTransportConfig::with_uri(
                    self.0.endpoint.uri.as_str(),
                )
                .max_json_response_size(8 * 1024 * 1024)
                .max_sse_event_size(8 * 1024 * 1024)
                .max_error_response_size(1024)
                .auth_header(self.0.credential.clone());
                let client = ClientConfig::new(
                    Default::default(),
                    Implementation::new(
                        env!("CARGO_PKG_NAME"),
                        env!("CARGO_PKG_VERSION"),
                    ),
                );
                tokio::time::timeout(
                    Duration::from_secs(25),
                    client
                        .serve(StreamableHttpClientTransport::with_client(http, config)),
                )
                .await
                .map_err(|_| Failure::Connection)?
                .map_err(|_| Failure::Connection)
            })
            .await
    }
    pub async fn connect(&self) -> Result<(), Failure> {
        self.session().await.map(|_| ())
    }
    pub async fn call(&self, name: &str, input: Value) -> Result<Value, Failure> {
        let Value::Object(args) = input else {
            return Err(Failure::InvalidInput);
        };
        let service = self.session().await?;
        let mut result = tokio::time::timeout(
            Duration::from_secs(30),
            service.call_tool(
                CallToolRequestParams::new(name.to_owned()).with_arguments(args),
            ),
        )
        .await
        .map_err(|_| Failure::Unconfirmed)?
        .map_err(|_| Failure::Unconfirmed)?;
        let mut data = result
            .structured_content
            .take()
            .ok_or(Failure::Unconfirmed)?;
        if result.is_error == Some(true) {
            let status = data["status"]
                .as_u64()
                .filter(|n| (400..=599).contains(n))
                .ok_or(Failure::Unconfirmed)? as u16;
            let message = data["message"]
                .as_str()
                .filter(|s| s.len() <= 2048)
                .unwrap_or("The dashboard rejected this operation.");
            return Err(Failure::Rejected {
                status,
                message: message.to_owned(),
            });
        }
        data.as_object_mut()
            .and_then(|map| map.remove("result"))
            .ok_or(Failure::Unconfirmed)
    }
}
