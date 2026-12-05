use super::super::updates::config::{self, Driver};
use super::*;
use std::collections::{BTreeSet, HashMap};

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Operation {
    Start,
    Stop,
    Restart,
}
impl Operation {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Start => "Start",
            Self::Stop => "Stop",
            Self::Restart => "Restart",
        }
    }
    pub(super) fn key(self) -> String {
        format!("applications.{}", self.name())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Scope {
    Container { target: String },
    Project { target: String },
}
impl Scope {
    pub(super) fn select(&self) -> Selection<'_> {
        match self {
            Self::Container { target } => Selection::Container(target),
            Self::Project { target } => Selection::Project(target),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Intent {
    pub host: String,
    pub selection: Scope,
    pub revision: String,
    pub operation: Operation,
}
impl Intent {
    pub(super) fn read(v: Value) -> Result<Self, Error> {
        let i: Self = serde_json::from_value(v)?;
        if !host(&i.host)
            || !sha(&i.revision)
            || !match &i.selection {
                Scope::Project { target } => project(target),
                Scope::Container { target } => sha(target),
            }
        {
            return Err(Error::bad("Invalid application selection."));
        }
        Ok(i)
    }
}
pub(in crate::ops) fn schema() -> Value {
    let hash = json!({"type":"string","pattern":"^[a-f0-9]{64}$"});
    object(
        json!({"host":{"type":"string","pattern":"^[a-z][a-z0-9-]{0,31}$"},"selection":{"oneOf":[
        object(json!({"kind":{"const":"container"},"target":hash}),&["kind","target"]),
        object(json!({"kind":{"const":"project"},"target":{"type":"string","pattern":"^[a-z0-9][a-z0-9._-]{0,79}$"}}),&["kind","target"])]},
        "operation":{"enum":["start","stop","restart"]},"revision":hash,"requestId":{"type":"string","format":"uuid"}}),
        &["host", "selection", "revision", "operation", "requestId"],
    )
}

/// Docker and OS operations affecting the same physical host must contend for the
/// same leases, even when operators configure multiple source names or proxy ports.
pub(super) fn host_keys(target: &Target, apps: &[Target]) -> Result<Vec<String>, Error> {
    let updates = config::load()?.targets;
    let bound = resolve_sources(
        application_sources(target).into_iter().collect(),
        &updates,
        apps,
        true,
    )?;
    let endpoint = target.endpoint.host_str().ok_or_else(config_error)?;
    let hosts = std::iter::once(endpoint)
        .chain(
            updates
                .iter()
                .filter(|u| bound.contains(&u.source))
                .map(|u| u.host.as_str()),
        )
        .collect::<BTreeSet<_>>();
    let mut keys = vec![];
    // Historical fingerprints place the Docker endpoint first, then sorted aliases.
    for host in std::iter::once(endpoint).chain(hosts) {
        let lock = format!("host:{}", sha256(host.to_lowercase().as_bytes()));
        if !keys.contains(&lock) {
            keys.push(lock);
        }
    }
    Ok(keys)
}

/// Preserve the existing descriptor field order for idempotency across the cutover.
pub(super) fn definition(
    op: Operation,
    extra: &[String],
) -> Result<(registry::Definition, String), Error> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Spec<'a> {
        key: String,
        label: String,
        description: &'a str,
        resource_class: &'a str,
        capability: String,
        resource_keys: Vec<&'a str>,
        timeout_ms: u32,
        attempt_limit: u8,
        retry_safe: bool,
        interval_seconds: Option<u32>,
        admission: &'a str,
    }
    let raw = serde_json::to_string(&Spec {
        key: op.key(),
        label: format!("{} applications", op.label()),
        description: "Apply an explicitly confirmed lifecycle operation to the exact observed application selection.",
        resource_class: "interactive",
        capability: format!("applications:{}", op.name()),
        resource_keys: std::iter::once("applications:inventory")
            .chain(extra.iter().map(String::as_str))
            .collect(),
        timeout_ms: 300000,
        attempt_limit: 1,
        retry_safe: false,
        interval_seconds: None,
        admission: "integration",
    })?;
    Ok((serde_json::from_str(&raw)?, raw))
}

pub(in crate::ops) async fn request(
    pool: &PgPool,
    actor: &str,
    mut data: Value,
) -> Result<Value, Error> {
    let request: Uuid = serde_json::from_value(
        data.as_object_mut()
            .and_then(|v| v.remove("requestId"))
            .ok_or_else(|| Error::bad("A request ID is required."))?,
    )?;
    let intent = Intent::read(data)?;
    if !crate::has_grant("jobs:run")
        || !crate::has_grant(&format!("applications:{}", intent.operation.name()))
    {
        return Err(Error::forbidden(
            "This account cannot request the selected operation.",
        ));
    }
    let apps = targets()?;
    let target = apps.iter().find(|t| t.id == intent.host).ok_or_else(|| {
        Error::precondition("This application host is not configured for control.")
    })?;
    let keys = host_keys(target, &apps)?;
    let (job, raw) = definition(intent.operation, &keys)?;
    let key = format!("{actor}:{request}");
    let mut tx = pool.begin().await?;
    lock_queue(&mut tx).await?;
    let (_, registered) = registry::definition(&mut tx, &job.key).await?;
    if registered != definition(intent.operation, &[])?.1 {
        return Err(Error::precondition(
            "Refresh the worker application catalog.",
        ));
    }
    let prior: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM job_runs WHERE idempotency_key=$1)",
    )
    .bind(&key)
    .fetch_one(&mut *tx)
    .await?;
    let mut label = job.label.clone();
    if !prior {
        let (inventory, fresh) = snapshot(&mut tx, &apps).await?;
        let h = inventory
            .as_ref()
            .and_then(|i| i.hosts.iter().find(|h| h.id == intent.host))
            .ok_or_else(|| Error::precondition("Refresh the application inventory."))?;
        let selection = intent.selection.select();
        let rows = h.select(selection, fresh)?;
        if revision(&rows, selection) != intent.revision {
            return Err(Error::conflict(
                "Application state changed. Refresh and confirm the current selection.",
            ));
        }
        let name = match selection {
            Selection::Project(p) => p,
            Selection::Container(_) => &rows[0].name,
        };
        label = format!("{} {name}", intent.operation.label());
    }
    let id =
        registry::enqueue_integration(&mut tx, &job, &raw, actor, &key, &intent, &label)
            .await?;
    tx.commit().await?;
    Ok(crate::ops::responses::id(id))
}

fn application_sources(a: &Target) -> Vec<String> {
    a.update_sources
        .clone()
        .unwrap_or_else(|| vec![a.id.clone()])
}
pub(in crate::ops) fn update_sources(
    source: &str,
    updates: &[config::Target],
) -> Result<BTreeSet<String>, Error> {
    resolve_sources(BTreeSet::from([source.into()]), updates, &targets()?, false)
}
fn resolve_sources(
    roots: BTreeSet<String>,
    updates: &[config::Target],
    apps: &[Target],
    require_binding: bool,
) -> Result<BTreeSet<String>, Error> {
    let mut groups = apps.iter().map(application_sources).collect::<Vec<_>>();
    let mut by_host: HashMap<String, Vec<String>> = HashMap::new();
    for u in updates {
        if matches!(u.driver, Driver::Docker { .. }) {
            if require_binding && !groups.iter().any(|a| a.contains(&u.source)) {
                return Err(config_error());
            }
            by_host
                .entry(u.host.to_lowercase())
                .or_default()
                .push(u.source.clone());
        }
    }
    groups.extend(by_host.into_values());
    let mut bound = roots;
    loop {
        let before = bound.len();
        for group in &groups {
            if group.iter().any(|s| bound.contains(s)) {
                bound.extend(group.iter().cloned());
            }
        }
        if bound.len() == before {
            break;
        }
    }
    Ok(bound)
}
