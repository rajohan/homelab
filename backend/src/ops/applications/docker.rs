use super::*;
use futures_util::{Stream, StreamExt, TryStreamExt, stream};
use reqwest::{Certificate, Client, Identity, Url};
use std::time::Duration;

fn mode() -> bool {
    std::env::var("NODE_ENV").is_ok_and(|s| s == "development")
}
impl Target {
    pub(super) fn check_endpoint(&self) -> Result<(), Error> {
        let u = &self.endpoint;
        let local = mode()
            && u.scheme() == "http"
            && matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        if (!local && (u.scheme() != "https" || self.tls.is_none()))
            || u.host().is_none()
            || u.path() != "/"
            || !u.username().is_empty()
            || u.password().is_some()
            || u.query().is_some()
            || u.fragment().is_some()
        {
            return Err(config_error());
        }
        if let Some(tls) = &self.tls {
            let valid = [&tls.ca, &tls.certificate, &tls.key].iter().all(|k| {
                k.strip_prefix("HOMELAB_DASHBOARD_").is_some_and(|s| {
                    !s.is_empty()
                        && s.len() <= 100
                        && s.bytes().all(|b| {
                            b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'
                        })
                })
            });
            if !valid {
                return Err(config_error());
            }
        }
        Ok(())
    }
    fn client(&self) -> Result<Client, Error> {
        // reqwest has no built-in crypto provider here and panics unless one is installed.
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let mut builder = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10));
        if let Some(tls) = &self.tls {
            let load = |k: &str| std::env::var(k).map_err(|_| config_error());
            let ca = Certificate::from_pem_bundle(load(&tls.ca)?.as_bytes())
                .map_err(|_| config_error())?;
            if ca.is_empty() {
                return Err(config_error());
            }
            builder = builder.tls_built_in_root_certs(false);
            for cert in ca {
                builder = builder.add_root_certificate(cert);
            }
            let pem = format!("{}\n{}", load(&tls.certificate)?, load(&tls.key)?);
            builder = builder.identity(
                Identity::from_pem(pem.as_bytes()).map_err(|_| config_error())?,
            );
        }
        builder.build().map_err(|_| config_error())
    }
}
#[derive(Deserialize)]
struct ContainerId {
    #[serde(rename = "Id")]
    id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Detail {
    pub id: String,
    pub name: String,
    image: String,
    config: Config,
    host_config: Namespaces,
    state: State,
    network_settings: Network,
    mounts: Vec<DockerMount>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Config {
    image: String,
    labels: Option<BTreeMap<String, String>>,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
struct Namespaces {
    network_mode: String,
    #[serde(default)]
    pid_mode: String,
    #[serde(default)]
    ipc_mode: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct State {
    status: String,
    exit_code: i32,
    started_at: String,
    finished_at: String,
    health: Option<Health>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Health {
    status: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Network {
    ports: Option<BTreeMap<String, Option<Vec<Published>>>>,
    networks: BTreeMap<String, serde::de::IgnoredAny>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Published {
    host_ip: String,
    host_port: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct DockerMount {
    #[serde(rename = "Type")]
    kind: String,
    source: String,
    destination: String,
    #[serde(rename = "RW")]
    rw: bool,
}

impl Detail {
    fn project(&self) -> Option<&str> {
        self.config
            .labels
            .as_ref()?
            .get("com.docker.compose.project")
            .map(String::as_str)
    }
    fn into_app(self, t: &Target) -> Result<App, Error> {
        let project = self.project().ok_or_else(http::failed)?.to_owned();
        let revision = sha256(&serde_json::to_vec(&(
            &self.id,
            &self.image,
            &self.state.status,
            self.state.health.as_ref().map(|h| &h.status),
            &self.state.started_at,
            &self.state.finished_at,
            &self.host_config,
        ))?);
        let container = self.name.strip_prefix('/').unwrap_or(&self.name).to_owned();
        let service = self
            .config
            .labels
            .as_ref()
            .and_then(|l| l.get("com.docker.compose.service"))
            .cloned()
            .unwrap_or_else(|| container.clone());
        let mut parents = [
            self.host_config.network_mode,
            self.host_config.pid_mode,
            self.host_config.ipc_mode,
        ]
        .into_iter()
        .filter_map(|m| m.strip_prefix("container:").map(str::to_owned))
        .collect::<Vec<_>>();
        parents.sort();
        parents.dedup();
        let bindings = self.network_settings.ports.unwrap_or_default();
        if bindings.len() > 128
            || self.network_settings.networks.len() > 32
            || self.mounts.len() > 64
        {
            return Err(http::failed());
        }
        let mut ports = vec![];
        for (container, published) in bindings {
            let values = published.unwrap_or_default();
            if values.len() > 8 {
                return Err(http::failed());
            }
            for p in values {
                ports.push(Port {
                    container: container.clone(),
                    host_address: p.host_ip,
                    host_port: p.host_port,
                });
            }
        }
        let app = App {
            id: format!("{}:{}", t.id, self.id),
            host: t.id.clone(),
            container_id: self.id,
            name: service,
            container_name: container,
            project,
            image: self.config.image,
            image_id: self.image,
            state: self.state.status,
            health: self.state.health.map(|h| h.status),
            started_at: self.state.started_at,
            revision,
            namespace_parents: Some(parents),
            action_revision: None,
            related_applications: None,
            ports,
            mounts: self
                .mounts
                .into_iter()
                .map(|m| Mount {
                    r#type: m.kind,
                    source: m.source,
                    destination: m.destination,
                    read_only: !m.rw,
                })
                .collect(),
            networks: self.network_settings.networks.into_keys().collect(),
        };
        if serde_json::to_vec(&app)?.len() > 32 * 1024 {
            return Err(http::failed());
        }
        Ok(app)
    }
    fn member(self, target: &Target) -> Result<Member, Error> {
        let labels = self.config.labels.as_ref();
        let label = |name: &str| labels.and_then(|m| m.get(name)).cloned();
        Ok(Member {
            depends_on: label("com.docker.compose.depends_on").unwrap_or_default(),
            service: label("com.docker.compose.service"),
            exit_code: self.state.exit_code,
            app: self.into_app(target)?,
        })
    }
}

pub(super) struct Member {
    pub app: App,
    pub service: Option<String>,
    pub depends_on: String,
    pub exit_code: i32,
}

pub(super) struct Docker<'a> {
    target: &'a Target,
    client: Client,
}
impl<'a> Docker<'a> {
    pub(super) fn new(target: &'a Target) -> Result<Self, Error> {
        Ok(Self {
            client: target.client()?,
            target,
        })
    }
    fn endpoint(&self, path: &str) -> Url {
        let mut url = self.target.endpoint.clone();
        url.set_path(&format!("/v1.47{path}"));
        url
    }
    async fn read<T: serde::de::DeserializeOwned>(
        &self,
        url: Url,
        limit: usize,
    ) -> Result<T, Error> {
        http::decode(
            self.client
                .get(url)
                .send()
                .await
                .map_err(|_| http::failed())?,
            limit,
        )
        .await
    }
    pub(super) async fn list(&self) -> Result<Vec<String>, Error> {
        let mut ids = vec![];
        let mut seen = HashSet::new();
        for project in &self.target.projects {
            let mut url = self.endpoint("/containers/json");
            url.query_pairs_mut()
                .append_pair("all", "true")
                .append_pair(
                    "filters",
                    &json!({"label":[format!("com.docker.compose.project={project}")]})
                        .to_string(),
                );
            let rows: Vec<ContainerId> = self.read(url, 2_000_000).await?;
            if rows.len() > 200 {
                return Err(http::failed());
            }
            for row in rows {
                if !sha(&row.id) {
                    return Err(http::failed());
                }
                if seen.insert(row.id.clone()) {
                    ids.push(row.id);
                }
            }
            if ids.len() > 200 {
                return Err(http::failed());
            }
        }
        Ok(ids)
    }
    pub(super) async fn inspect(&self, id: &str) -> Result<Detail, Error> {
        if !sha(id) {
            return Err(http::failed());
        }
        let row: Detail = self
            .read(self.endpoint(&format!("/containers/{id}/json")), 512 * 1024)
            .await?;
        if row.id != id
            || !row
                .project()
                .is_some_and(|p| self.target.projects.iter().any(|v| v == p))
        {
            return Err(http::failed());
        }
        Ok(row)
    }
    /// Keep up to four read-only inspections in flight and preserve selection order.
    pub(super) fn members(
        &self,
        ids: Vec<String>,
    ) -> impl Stream<Item = Result<Member, Error>> {
        stream::iter(ids)
            .map(move |id| async move { self.member(&id).await })
            .buffered(4)
    }
    pub(super) async fn inventory(&self) -> Result<Vec<App>, Error> {
        let mut apps = vec![];
        let mut total = 2;
        let mut rows = self.members(self.list().await?);
        while let Some(member) = rows.try_next().await? {
            total += serde_json::to_vec(&member.app)?.len() + 1;
            if total > 1024 * 1024 {
                return Err(http::failed());
            }
            apps.push(member.app);
        }
        Ok(apps)
    }
    pub(super) async fn member(&self, id: &str) -> Result<Member, Error> {
        self.inspect(id).await?.member(self.target)
    }
    pub(super) async fn act(
        &self,
        id: &str,
        op: control::Operation,
    ) -> Result<(), Error> {
        if !sha(id) {
            return Err(http::failed());
        }
        let mut url = self.endpoint(&format!("/containers/{id}/{}", op.name()));
        if op != control::Operation::Start {
            url.query_pairs_mut().append_pair("t", "30");
        }
        let result = self
            .client
            .post(url)
            .timeout(Duration::from_secs(40))
            .send()
            .await
            .map_err(|_| http::failed())?;
        match result.status().as_u16() {
            204 => Ok(()),
            304 if op != control::Operation::Restart => Ok(()),
            _ => Err(Error::precondition(
                "Container operation failed. Verify its current state before retrying.",
            )),
        }
    }
}
