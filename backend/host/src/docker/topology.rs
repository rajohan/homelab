use super::{
    Result,
    engine::{Compose, docker},
    id,
};
use regex::Regex;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Component, Path},
    sync::LazyLock,
};

const KEYS: [&str; 3] = ["network_mode", "pid", "ipc"];
const IDENTITY: &str = r#"[{{json .Id}},{{json .Name}},{{json .Config.Image}},{{json .Image}},{{json .State.Status}},{{json .State.StartedAt}},{{json (index .Config.Labels "com.docker.compose.project")}},{{json (index .Config.Labels "com.docker.compose.service")}},[{{json .HostConfig.NetworkMode}},{{json .HostConfig.PidMode}},{{json .HostConfig.IpcMode}}],{{json .Mounts}}]"#;
#[derive(PartialEq, serde::Deserialize)]
pub(super) struct Instance {
    pub id: String,
    pub name: String,
    pub image: String,
    pub installed: String,
    state: String,
    started_at: String,
    pub project: String,
    pub service: String,
    bindings: [String; 3],
    mounts: Vec<Value>,
}
impl Instance {
    pub fn running(&self) -> bool {
        self.state == "running"
    }
    pub async fn read(name: &str) -> Result<Self> {
        let raw = docker(&["inspect", "--format", IDENTITY, name], 30).await?;
        let mut instance: Self = serde_json::from_str(&raw)?;
        if !super::id(&instance.id)
            || !super::digest(&instance.installed)
            || !matches!(instance.state.as_str(), "running" | "created" | "exited")
        {
            return Err("container_changed".into());
        }
        for m in &mut instance.mounts {
            let o = m.as_object_mut().ok_or("invalid_mount")?;
            if o.get("Type") == Some(&json!("volume"))
                && let Some(mode) = o.get("Mode").and_then(Value::as_str)
            {
                // Compose can add its default SELinux 'z' to anonymous volumes.
                let normalized = mode
                    .split(',')
                    .filter(|p| !p.is_empty() && *p != "z")
                    .collect::<Vec<_>>()
                    .join(",");
                o.insert("Mode".into(), normalized.into());
            }
            if o["Source"].as_str().is_none() || o["Destination"].as_str().is_none() {
                return Err("invalid_mount".into());
            }
        }
        instance.mounts.sort_by(|a, b| {
            a["Destination"]
                .as_str()
                .cmp(&b["Destination"].as_str())
                .then(a["Source"].as_str().cmp(&b["Source"].as_str()))
        });
        Ok(instance)
    }
    fn verify_mounts(&self, service: &Value) -> Result<()> {
        static CODE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?i:\.(?:py|pyc|js|mjs|cjs|jsx|ts|tsx|so|node))$|^/app(?:$|/(?:src|lib|services|providers|api|utils|cw_platform)(?:/|$))").unwrap()
        });
        let compiled = service
            .get("volumes")
            .map(|v| v.as_array().ok_or("invalid_compose_mounts"))
            .transpose()?;
        for dest in self
            .mounts
            .iter()
            .map(|v| &v["Destination"])
            .chain(compiled.into_iter().flatten().map(|v| &v["target"]))
        {
            let path = Path::new(dest.as_str().ok_or("invalid_mount")?);
            if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir)
            {
                return Err("invalid_mount".into());
            }
            let normalized = path.components().collect::<std::path::PathBuf>();
            if CODE.is_match(normalized.to_str().ok_or("invalid_mount")?) {
                return Err("local_code_override".into());
            }
        }
        Ok(())
    }
    pub async fn health(&self) -> Result<bool> {
        let state: Value = serde_json::from_str(
            &docker(&["inspect", "--format", "{{json .State}}", &self.id], 30).await?,
        )?;
        if state["Status"] != "running"
            || state
                .get("Health")
                .is_some_and(|h| h["Status"] != "healthy")
        {
            return Err("container_unhealthy".into());
        }
        Ok(state["Health"]["Status"] == "healthy")
    }
}

fn providers(service: &Value) -> impl Iterator<Item = &str> {
    KEYS.iter()
        .filter_map(|k| service[k].as_str()?.strip_prefix("service:"))
}
fn order(config: &Value, root: &str, approved: &[String]) -> Result<Vec<String>> {
    let services = config["services"].as_object().ok_or("invalid_services")?;
    if !services.contains_key(root) {
        return Err("unknown_compose_service".into());
    }
    let mut selected = BTreeSet::from([root.to_owned()]);
    loop {
        let added = services
            .iter()
            .filter(|(s, v)| {
                !selected.contains(*s) && providers(v).any(|p| selected.contains(p))
            })
            .map(|(s, _)| s.clone())
            .collect::<Vec<_>>();
        if added.is_empty() {
            break;
        }
        selected.extend(added);
        if selected.len() > 31 {
            return Err("unapproved_namespace_clients".into());
        }
    }
    let mut required = approved.iter().cloned().collect::<BTreeSet<_>>();
    required.insert(root.into());
    if required != selected || required.len() != approved.len() + 1 {
        return Err("unapproved_namespace_clients".into());
    }
    let mut ordered = Vec::new();
    let mut pending = selected;
    while !pending.is_empty() {
        let next = pending
            .iter()
            .find(|s| providers(&services[*s]).all(|p| !pending.contains(p)))
            .cloned()
            .ok_or("namespace_cycle")?;
        pending.remove(&next);
        ordered.push(next);
    }
    Ok(ordered)
}

pub(super) struct Plan {
    pub members: Vec<Instance>,
}
impl Plan {
    pub fn member(&self, service: &str) -> Result<&Instance> {
        self.members
            .iter()
            .find(|s| s.service == service)
            .ok_or_else(|| "missing_namespace_member".into())
    }
    pub async fn prepare(compose: &Compose<'_>, config: &Value) -> Result<Self> {
        let r = compose.recipe;
        let mut members = Vec::new();
        for name in order(config, &r.service, &r.namespace_dependents)? {
            let identity = compose.run(&["ps", "--all", "--quiet", &name], 30).await?;
            if !id(&identity) {
                return Err("nonunique_compose_container".into());
            }
            let s = Instance::read(&identity).await?;
            if s.id != identity
                || s.project != r.project
                || s.service != name
                || s.image != config["services"][&name]["image"]
            {
                return Err("container_changed".into());
            }
            s.verify_mounts(&config["services"][&name])?;
            members.push(s);
        }
        let plan = Self { members };
        for s in &plan.members {
            for reference in s
                .bindings
                .iter()
                .filter_map(|v| v.strip_prefix("container:"))
            {
                let other = Instance::read(reference).await?;
                if other.project != r.project
                    || !other.running()
                        && (s.running() || !plan.members.iter().any(|p| p.id == other.id))
                {
                    return Err("namespace_provider_changed".into());
                }
            }
        }
        plan.verify().await?;
        Ok(plan)
    }
    pub async fn verify(&self) -> Result<()> {
        let ids = self
            .members
            .iter()
            .map(|s| s.id.as_str())
            .collect::<BTreeSet<_>>();
        for s in &self.members {
            if Instance::read(&s.id).await? != *s {
                return Err("container_changed".into());
            }
        }
        let all = docker(&["ps", "--all", "--quiet", "--no-trunc"], 30).await?;
        let all = all.split_whitespace().collect::<BTreeSet<_>>();
        if all.len() > 500 || !ids.is_subset(&all) || all.iter().any(|s| !id(s)) {
            return Err("namespace_membership_changed".into());
        }
        let other = all.difference(&ids).copied().collect::<Vec<_>>();
        for group in other.chunks(50) {
            let mut args = vec![
                "inspect",
                "--format",
                r#"[{{json .Id}},{{json .HostConfig.NetworkMode}},{{json .HostConfig.PidMode}},{{json .HostConfig.IpcMode}}]"#,
            ];
            args.extend_from_slice(group);
            let mut seen = BTreeSet::new();
            for line in docker(&args, 30).await?.lines() {
                let [identity, network, pid, ipc]: [String; 4] =
                    serde_json::from_str(line)?;
                if [network, pid, ipc]
                    .iter()
                    .filter_map(|v| v.strip_prefix("container:"))
                    .any(|s| ids.contains(s))
                    || !group.contains(&identity.as_str())
                    || !seen.insert(identity)
                {
                    return Err("unapproved_namespace_clients".into());
                }
            }
            if seen.len() != group.len() {
                return Err("namespace_membership_changed".into());
            }
        }
        Ok(())
    }
    pub async fn stop_dependents(&self, c: &Compose<'_>) -> Result<()> {
        let mut args = vec!["stop", "--timeout", "30"];
        args.extend(
            self.members
                .iter()
                .rev()
                .filter(|s| s.service != c.recipe.service && s.running())
                .map(|s| s.service.as_str()),
        );
        if args.len() > 3 {
            c.run(&args, 30 * (args.len() as u64 - 2)).await?;
        }
        Ok(())
    }
    pub async fn restore(
        &self,
        c: &Compose<'_>,
        candidate: &str,
        image_id: &str,
    ) -> Result<(Instance, Vec<Value>, bool)> {
        let mut replacements = Vec::new();
        let mut current = BTreeMap::new();
        let mut health = false;
        for before in &self.members {
            let root = before.service == c.recipe.service;
            if !root {
                c.up(&before.service, before.running(), true).await?;
            }
            let after = Instance::read(&before.name).await?;
            let (pin, image) = if root {
                (candidate, image_id)
            } else {
                (before.image.as_str(), before.installed.as_str())
            };
            if after.image != pin
                || after.installed != image
                || after.name != before.name
                || after.project != before.project
                || after.service != before.service
                || after.running() != before.running()
                || after.mounts != before.mounts
            {
                return Err("container_recovery_incomplete".into());
            }
            if !root {
                replacements.push(json!({"previousId":before.id,"containerId":after.id,"installed":after.installed,"name":after.name.trim_start_matches('/'),"image":after.image}));
            }
            current.insert(&before.id, after);
        }
        for before in &self.members {
            let after = &current[&before.id];
            if Instance::read(&after.id).await? != *after {
                return Err("container_changed".into());
            }
            if after.running()
                && after.health().await?
                && after.service == c.recipe.service
            {
                health = true;
            }
            for (old, new) in before.bindings.iter().zip(&after.bindings) {
                let expected = old
                    .strip_prefix("container:")
                    .and_then(|i| current.get(&i.to_owned()))
                    .map(|s| format!("container:{}", s.id));
                if new != expected.as_deref().unwrap_or(old) {
                    return Err("namespace_recovery_incomplete".into());
                }
            }
        }
        let root = self.member(&c.recipe.service)?;
        Ok((
            current.remove(&root.id).ok_or("missing_namespace_member")?,
            replacements,
            health,
        ))
    }
}
