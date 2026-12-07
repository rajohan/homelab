use super::regex;
use crate::Error;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{collections::HashSet, env, fs::OpenOptions, io::Read, path::Path};
use uuid::Uuid;

fn port() -> u16 {
    22
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Publisher {
    id: String,
    label: String,
    publisher: Uuid,
}
#[derive(Clone)]
pub(super) struct Source {
    pub id: String,
    pub label: String,
    pub publisher: Option<Uuid>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::ops) struct Target {
    pub id: String,
    pub label: String,
    pub source: String,
    pub host: String,
    pub user: String,
    #[serde(default = "port")]
    pub port: u16,
    pub identity_file: String,
    pub known_hosts_file: String,
    #[serde(default)]
    pub sudo: bool,
    pub driver: Driver,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::ops) struct Environment {
    pub command: Vec<String>,
    pub variables: Vec<String>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(in crate::ops) enum Driver {
    Apt,
    HomeAssistant {
        vmid: u16,
        guest: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        tls_server_name: Option<String>,
        item: String,
    },
    Docker {
        name: String,
        project: String,
        service: String,
        directory: String,
        file: String,
        image_file: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        tracking_tag: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        namespace_dependents: Option<Vec<String>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        health_checks: Option<Vec<Vec<String>>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        environment: Option<Environment>,
    },
    Native {
        item: String,
        release: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        inspect: Option<Vec<String>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        install: Option<Vec<String>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        recipe: Option<Recipe>,
        health: Vec<String>,
    },
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::ops) struct Link {
    path: String,
    member: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(in crate::ops) enum Recipe {
    Tool {
        application: String,
        directory: String,
        inventory: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        wrapper: Option<String>,
        links: Vec<Link>,
    },
    Component {
        application: String,
        component: String,
        binary: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        service: Option<String>,
    },
    Binary {
        application: String,
        binary: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        service: Option<String>,
    },
    OpenClaw {
        application: String,
        command: Vec<String>,
        service: String,
    },
    Codex {
        application: String,
        prefix: String,
        node: String,
        npm: String,
        user: String,
    },
    Exporter {
        application: String,
        directory: String,
        service: String,
    },
    Nextcloud {
        application: String,
        directory: String,
        php: String,
        user: String,
    },
}
pub(super) fn path(s: &str) -> bool {
    s.len() <= 500
        && regex!(r"^/(?:[a-zA-Z0-9_.-]+/)*[a-zA-Z0-9_.-]+$").is_match(s)
        && !s.split('/').any(|p| p == "..")
}
fn service(s: &str) -> bool {
    regex!(r"^[a-zA-Z0-9][a-zA-Z0-9_.@-]{0,99}\.service$").is_match(s)
}
pub(super) fn user(s: &str) -> bool {
    regex!(r"^[a-z_][a-z0-9_-]{0,31}$").is_match(s)
}
pub(super) fn id(s: &str) -> bool {
    regex!(r"^[a-z][a-z0-9-]{0,47}$").is_match(s)
}
fn bound(s: &str, n: usize) -> bool {
    !s.is_empty() && s.encode_utf16().count() <= n
}
fn command(args: &[String]) -> bool {
    args.len() <= 30
        && args.first().is_some_and(|s| s.starts_with('/'))
        && args
            .iter()
            .all(|s| bound(s, 500) && !s.chars().any(char::is_control))
}
fn unique(values: &[String]) -> bool {
    values.iter().collect::<HashSet<_>>().len() == values.len()
}
pub(super) fn release(s: &str) -> bool {
    super::feeds::source(s).is_some()
}
impl Recipe {
    fn matches(&self, provider: &str) -> bool {
        match self {
            Self::Tool {
                application,
                directory,
                inventory,
                wrapper,
                links,
            } => {
                application == provider
                    && matches!(provider, "bun" | "node" | "github-cli")
                    && path(directory)
                    && path(inventory)
                    && wrapper.as_deref().is_none_or(path)
                    && links.len() <= 3
                    && links.iter().all(|l| {
                        path(&l.path)
                            && matches!(
                                l.member.as_str(),
                                "bun" | "gh" | "bin/node" | "bin/npm" | "bin/npx"
                            )
                    })
            }
            Self::Component {
                application,
                component,
                binary,
                service: unit,
            } => {
                application == provider
                    && matches!(
                        (provider, component.as_str()),
                        (
                            "victoriametrics",
                            "victoriametrics"
                                | "vmalert"
                                | "vmbackup"
                                | "vmctl"
                                | "vmrestore"
                        ) | ("alertmanager", "amtool")
                            | ("prometheus", "promtool")
                    )
                    && path(binary)
                    && unit.as_deref().is_none_or(service)
            }
            Self::Binary {
                application,
                binary,
                service: unit,
            } => {
                application == provider
                    && path(binary)
                    && match provider {
                        // The host tool is a command, not a service.
                        "homelab-host" => {
                            binary == "/usr/local/libexec/homelab-host" && unit.is_none()
                        }
                        "adguard-home" | "adguardhome-sync" | "node-exporter"
                        | "smartctl-exporter" | "blackbox-exporter" | "alertmanager"
                        | "alloy" | "loki" | "traefik" => {
                            unit.as_deref().is_some_and(service)
                        }
                        _ => false,
                    }
            }
            Self::OpenClaw {
                application,
                command: args,
                service: unit,
            } => {
                application == provider
                    && provider == "openclaw"
                    && command(args)
                    && service(unit)
            }
            Self::Codex {
                application,
                prefix,
                node,
                npm,
                user: account,
            } => {
                application == provider
                    && provider == "codex"
                    && path(prefix)
                    && path(node)
                    && path(npm)
                    && user(account)
            }
            Self::Exporter {
                application,
                directory,
                service: unit,
            } => {
                application == provider
                    && provider == "pve-exporter"
                    && path(directory)
                    && service(unit)
            }
            Self::Nextcloud {
                application,
                directory,
                php,
                user: account,
            } => {
                application == provider
                    && provider == "nextcloud"
                    && path(directory)
                    && path(php)
                    && user(account)
            }
        }
    }
}
impl Target {
    pub fn revision(&self) -> String {
        crate::ops::sha256(&serde_json::to_vec(self).expect("target serialization"))
    }
    pub fn address(&self) -> String {
        let host = self.host.to_ascii_lowercase();
        if let Driver::HomeAssistant { vmid, .. } = &self.driver {
            format!("{host}/qemu/{vmid}")
        } else {
            host
        }
    }
    /// Jobs can share a queue lock even when different SSH ports route to different guests.
    pub fn same_endpoint(&self, other: &Target) -> bool {
        self.port == other.port && self.address() == other.address()
    }
    pub fn sole_endpoint_for_source(&self, targets: &[Target]) -> bool {
        targets
            .iter()
            .filter(|t| t.source == self.source)
            .all(|t| t.same_endpoint(self))
    }
    pub fn host_key(&self) -> String {
        let address = self.address();
        let endpoint = if self.port == port() {
            address
        } else {
            format!("{address}:{}", self.port)
        };
        format!("host:{}", crate::ops::sha256(endpoint.as_bytes()))
    }
    pub fn resource_keys(&self) -> Vec<String> {
        let mut keys = vec![
            format!("updates:{}", self.source),
            format!(
                "host:{}",
                crate::ops::sha256(self.host.to_ascii_lowercase().as_bytes())
            ),
        ];
        if matches!(self.driver, Driver::HomeAssistant { .. }) {
            keys.push(format!(
                "host:{}",
                crate::ops::sha256(self.address().as_bytes())
            ));
        }
        keys
    }
    pub fn policy(&self) -> bool {
        !matches!(&self.driver,Driver::HomeAssistant{item,..} if item!="ha:core"&&!item.starts_with("ha:card:"))
    }
    pub fn digest_policy(&self) -> bool {
        matches!(&self.driver,Driver::Docker{tracking_tag,..} if tracking_tag.as_deref().unwrap_or("latest")=="latest")
    }
    pub fn latest(&self) -> bool {
        matches!(&self.driver,Driver::HomeAssistant{item,..} if matches!(item.as_str(),"ha:addon:*"|"ha:supervisor"))
    }
    fn valid(&self) -> bool {
        id(&self.id)
            && id(&self.source)
            && bound(&self.label, 100)
            && bound(&self.host, 253)
            && regex!(r"^[a-zA-Z0-9][a-zA-Z0-9.-]*$").is_match(&self.host)
            && user(&self.user)
            && self.port > 0
            && path(&self.identity_file)
            && path(&self.known_hosts_file)
            && match &self.driver {
                Driver::Apt => true,
                Driver::HomeAssistant {
                    vmid,
                    guest,
                    tls_server_name,
                    item,
                } => {
                    *vmid == 105
                        && guest == "homeassistant"
                        && matches!(
                            item.as_str(),
                            "ha:core"
                                | "ha:os"
                                | "ha:supervisor"
                                | "ha:addon:*"
                                | "ha:card:bubble-card"
                        )
                        && tls_server_name.as_ref().is_none_or(|s| {
                            s.len() <= 253
                                && s.split('.').count() >= 2
                                && s.split('.').all(|l| {
                                    regex!(
                                        r"^[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?$"
                                    )
                                    .is_match(l)
                                })
                        })
                }
                Driver::Docker {
                    name,
                    project,
                    service,
                    directory,
                    file,
                    image_file,
                    tracking_tag,
                    namespace_dependents,
                    health_checks,
                    environment,
                } => {
                    let root = format!("{directory}/");
                    regex!(r"^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,99}$").is_match(name)&&id(project)&&id(service)&&path(directory)&&[file,image_file].into_iter().all(|s|path(s)&&s.starts_with(&root))&&tracking_tag.as_ref().is_none_or(|s|regex!(r"^[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}$").is_match(s))&&
                namespace_dependents.as_ref().is_none_or(|l|l.len()<=30&&unique(l)&&l.iter().all(|s|id(s)))&&health_checks.as_ref().is_none_or(|l|l.len()<=10&&l.iter().all(|c|command(c)))&&environment.as_ref().is_none_or(|e|command(&e.command)&&(1..=100).contains(&e.variables.len())&&unique(&e.variables)&&e.variables.iter().all(|s|regex!(r"^[A-Z_][A-Z0-9_]{0,99}$").is_match(s)&&!regex!(r"^(?:COMPOSE_|DOCKER_|LD_|DYLD_|PYTHON|BASH|SHELL)").is_match(s)&&!matches!(s.as_str(),"PATH"|"HOME"|"ENV"|"IFS"|"LC_ALL"|"LANG")))
                }
                Driver::Native {
                    item,
                    release: provider,
                    inspect,
                    install,
                    recipe,
                    health,
                } => {
                    bound(item, 200)
                        && release(provider)
                        && command(health)
                        && match (recipe, inspect, install) {
                            (Some(r), None, None) => r.matches(provider),
                            (None, Some(i), Some(a)) => {
                                command(i)
                                    && command(a)
                                    && a.iter().any(|s| s.contains("{version}"))
                            }
                            _ => false,
                        }
                }
            }
    }
}
fn input_targets() -> Result<Vec<Target>, Error> {
    let inline = env::var("HOMELAB_DASHBOARD_UPDATE_TARGETS").ok();
    let file = env::var("HOMELAB_DASHBOARD_UPDATE_TARGETS_FILE").ok();
    let invalid = || Error::bad("Invalid update target configuration.");
    let raw = match (inline, file) {
        (Some(_), Some(_)) => return Err(invalid()),
        (Some(raw), None) => raw,
        (None, None) => return Ok(vec![]),
        (None, Some(file)) => {
            let p = Path::new(&file);
            if !p.is_absolute() {
                return Err(invalid());
            }
            let mut options = OpenOptions::new();
            options.read(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
            }
            let f = options.open(p).map_err(|_| invalid())?;
            let stat = f.metadata().map_err(|_| invalid())?;
            if !stat.is_file() || stat.len() > 1_048_576 {
                return Err(invalid());
            }
            let mut s = String::new();
            f.take(1_048_577)
                .read_to_string(&mut s)
                .map_err(|_| invalid())?;
            if s.len() > 1_048_576 {
                return Err(invalid());
            }
            s
        }
    };
    serde_json::from_str(&raw).map_err(|_| invalid())
}
pub(in crate::ops) struct Config {
    pub(in crate::ops) targets: Vec<Target>,
    pub(super) sources: Vec<Source>,
}
impl Config {
    pub(in crate::ops) fn source_ids(&self) -> Vec<String> {
        self.sources.iter().map(|s| s.id.clone()).collect()
    }
}
pub(in crate::ops) fn load() -> Result<Config, Error> {
    let invalid = || Error::bad("Invalid update source or target configuration.");
    let targets = input_targets()?;
    let publishers: Vec<Publisher> = serde_json::from_str(
        &env::var("HOMELAB_DASHBOARD_UPDATE_SOURCES").unwrap_or("[]".into()),
    )
    .map_err(|_| invalid())?;
    if publishers.len() > 100 || targets.len() > 100 {
        return Err(invalid());
    }
    let mut ids = HashSet::new();
    let mut accounts = HashSet::new();
    let mut sources = Vec::new();
    for p in publishers {
        if !regex!(r"^[a-z][a-z0-9-]{0,63}$").is_match(&p.id)
            || !bound(&p.label, 100)
            || !ids.insert(p.id.clone())
            || !accounts.insert(p.publisher)
        {
            return Err(invalid());
        }
        sources.push(Source {
            id: p.id,
            label: p.label,
            publisher: Some(p.publisher),
        });
    }
    let mut owner = None;
    let mut keys = HashSet::new();
    let mut target_ids = HashSet::new();
    for t in &targets {
        if !t.valid() || !target_ids.insert(&t.id) {
            return Err(invalid());
        }
        let (kind, software) = match &t.driver {
            Driver::Apt => ("apt", "apt"),
            Driver::Docker { name, .. } => ("docker", name.as_str()),
            Driver::Native { item, .. } => ("native", item.as_str()),
            Driver::HomeAssistant {
                item,
                vmid,
                guest,
                tls_server_name,
            } => {
                let key = json!([
                    t.host,
                    t.user,
                    t.port,
                    t.sudo,
                    t.known_hosts_file,
                    t.identity_file,
                    vmid,
                    guest,
                    tls_server_name
                ]);
                if owner.as_ref().is_some_and(|old| old != &key) {
                    return Err(invalid());
                }
                owner = Some(key);
                ("home-assistant", item.as_str())
            }
        };
        if !keys.insert((&t.source, kind, software))
            || ((kind == "home-assistant") != (t.source == "ha"))
        {
            return Err(invalid());
        }
    }
    if owner.is_some() {
        if !ids.insert("ha".into()) {
            return Err(invalid());
        }
        sources.push(Source {
            id: "ha".into(),
            label: "Home Assistant".into(),
            publisher: None,
        });
    }
    if targets.iter().any(|t| !ids.contains(&t.source)) {
        return Err(invalid());
    }
    Ok(Config { sources, targets })
}
