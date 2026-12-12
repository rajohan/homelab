use super::*;
use crate::compose_file::Names;

pub(super) struct Document {
    pub original: Vec<u8>,
    current: Vec<u8>,
    path: PathBuf,
}
pub(super) struct Documents {
    pub files: BTreeMap<&'static str, Document>,
}
impl Documents {
    pub fn capture(t: &Recipe, dir: &Path, observed: &Value) -> Result<Self> {
        let mut files = BTreeMap::new();
        for (name, key, path) in [
            ("compose", "composeHash", Some(&t.compose_file)),
            ("browser", "browserHash", t.browser_config_file.as_ref()),
            ("code", "codeHash", t.local_code_config_file.as_ref()),
        ] {
            if let Some(path) = path {
                let original = files::read(path, 2_000_000)?;
                if observed[key] != bytes_hash(&original) {
                    return Err("configuration_changed".into());
                }
                files::replace(&dir.join(format!("{name}.before")), &original, None)?;
                files.insert(
                    name,
                    Document {
                        path: path.clone(),
                        current: original.clone(),
                        original,
                    },
                );
            }
        }
        Ok(Self { files })
    }
    pub fn original_runtimes(&self) -> Result<Value> {
        let mut map = Map::new();
        for name in ["browser", "code"] {
            if let Some(doc) = self.files.get(name) {
                map.insert(name.to_owned(), serde_json::from_slice(&doc.original)?);
            }
        }
        Ok(Value::Object(map))
    }
    pub fn write(&mut self, name: &str, bytes: &[u8]) -> Result<()> {
        let d = self.files.get_mut(name).ok_or("configuration_changed")?;
        if bytes != d.current.as_slice() {
            files::replace(&d.path, bytes, Some(&d.current))?;
            d.current = bytes.to_vec();
        } else if files::read(&d.path, 2_000_000)? != d.current {
            return Err("configuration_changed".into());
        }
        Ok(())
    }
    pub fn write_runtimes(&mut self, runtimes: &Value) -> Result<()> {
        for (key, v) in runtimes.as_object().ok_or("configuration_changed")? {
            let mut sorted = v.clone();
            sorted.sort_all_objects();
            self.write(key, &serde_json::to_vec(&sorted)?)?;
        }
        Ok(())
    }
    pub fn verify(&self) -> Result<()> {
        for d in self.files.values() {
            if files::read(&d.path, 2_000_000)? != d.current {
                return Err("configuration_changed".into());
            }
        }
        Ok(())
    }
    pub fn restore(&mut self) -> Result<()> {
        for key in ["compose", "browser", "code"] {
            if let Some(doc) = self.files.get(key) {
                let source = doc.original.clone();
                self.write(key, &source)?;
            }
        }
        Ok(())
    }
}

impl Recipe {
    /// The site's Compose file from the release's dashboard image, with the release's
    /// image references in place of its `"{{image:ROLE}}"` entries.
    pub(super) async fn sourced(
        &self,
        site: &str,
        release: &Release<'_>,
    ) -> Result<Vec<u8>> {
        static ENTRY: std::sync::LazyLock<regex::Regex> =
            std::sync::LazyLock::new(|| {
                regex::Regex::new(r#""\{\{image:([a-z-]+)\}\}""#)
                    .expect("literal image entry")
            });
        let image = release
            .images
            .get("dashboard")
            .ok_or("release_incomplete")?;
        let known = !site.is_empty()
            && site.len() <= 50
            && site
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-');
        if !known {
            return Err("compose_source".into());
        }
        let (status, text) = command::capture_in(
            "/usr/bin/docker",
            [
                "run",
                "--rm",
                "--network=none",
                "--read-only",
                "--entrypoint=/bin/cat",
                image,
                &format!("/app/deploy/sites/{site}/compose.yaml"),
            ],
            false,
            Duration::from_secs(60),
            Some(&self.directory),
        )
        .await?;
        if !status.success() || text.trim().is_empty() {
            return Err("compose_source".into());
        }
        let mut missing = false;
        let rendered = ENTRY.replace_all(&text, |entry: &regex::Captures<'_>| {
            match release.images.get(&entry[1]) {
                Some(reference) => (*reference).to_owned(),
                None => {
                    missing = true;
                    String::new()
                }
            }
        });
        if missing || rendered.contains("{{image:") {
            return Err("compose_source".into());
        }
        Ok(rendered.into_owned().into_bytes())
    }
    /// What the release's Compose file resolves to with this host's environment, read
    /// from a copy beside the journal while the installed file is still in use. Every
    /// service of the recipe must run the release's image there.
    pub(super) async fn candidate(
        &self,
        dir: &Path,
        compose: &[u8],
        release: &Release<'_>,
    ) -> Result<Value> {
        let file = dir.join("compose.candidate");
        files::replace(&file, compose, None)?;
        let resolved = self
            .resolved(Some(&file))
            .await
            .map_err(|_| "compose_source")?;
        for s in &self.services {
            let wanted = release
                .images
                .get(s.app.as_str())
                .ok_or("release_incomplete")?;
            if resolved["services"][&s.name]["image"] != *wanted {
                return Err("compose_source".into());
            }
        }
        Ok(resolved)
    }
}

/// The environment names a release adds to and takes out of the Compose file.
#[derive(Default)]
pub(super) struct Environment {
    add: Names,
    remove: Names,
}
impl Recipe {
    /// The names the Compose sources inside an image pass through, by service. An image
    /// from before they were included gives `None`. A read that fails is an error, so
    /// the preparation is tried again instead of leaving the release's names out.
    async fn declared(&self, image: &str) -> Result<Option<Names>> {
        let (status, text) = command::capture_in(
            "/usr/bin/docker",
            [
                "run",
                "--rm",
                "--network=none",
                "--read-only",
                "--entrypoint=/bin/sh",
                image,
                "-c",
                "ls /app/deploy/compose*.yaml >/dev/null 2>&1 || exit 0; cat /app/deploy/compose*.yaml",
            ],
            false,
            Duration::from_secs(60),
            Some(&self.directory),
        )
        .await?;
        if !status.success() {
            return Err("environment_names_unreadable".into());
        }
        Ok((!text.trim().is_empty()).then(|| crate::compose_file::passed_through(&text)))
    }
}
impl Environment {
    /// Only what the release itself changed is carried over: a name it passes through
    /// that the running release did not is added, and a name the running release passed
    /// through that it no longer does is removed. Everything else in the file is the
    /// operator's and stays, including a name the operator chose to leave out. A running
    /// release from before its sources were in the image gives no changes. A service
    /// whose sources have no `environment` mapping passes nothing through.
    pub async fn plan(t: &Recipe, release: &Release<'_>, config: &Value) -> Result<Self> {
        let running = t
            .services
            .iter()
            .find(|s| s.app == "dashboard")
            .and_then(|s| config["services"][&s.name]["image"].as_str());
        let (Some(running), Some(next)) = (running, release.images.get("dashboard"))
        else {
            return Ok(Self::default());
        };
        let (Some(before), Some(wanted)) =
            (t.declared(running).await?, t.declared(next).await?)
        else {
            return Ok(Self::default());
        };
        let none = std::collections::BTreeSet::new();
        let mut plan = Self::default();
        for s in &t.services {
            let before = before.get(&s.name).unwrap_or(&none);
            let wanted = wanted.get(&s.name).unwrap_or(&none);
            let present = config["services"][&s.name]["environment"].as_object();
            let has = |name: &String| present.is_some_and(|map| map.contains_key(name));
            let add = wanted.difference(before).filter(|name| !has(name));
            let remove = before.difference(wanted).filter(|name| has(name));
            plan.add.insert(s.name.clone(), add.cloned().collect());
            plan.remove
                .insert(s.name.clone(), remove.cloned().collect());
        }
        Ok(plan)
    }
    /// Writes the plan into the Compose text. Afterwards the plan holds what changed.
    pub fn apply(&mut self, source: &[u8]) -> Result<Vec<u8>> {
        let (text, removed) =
            crate::compose_file::sync_environment(source, &self.add, &self.remove)?;
        self.remove = removed;
        Ok(text)
    }
    /// Whether the resolved configuration is the expected one apart from the planned
    /// names, which must be there when added and gone when removed. Their values come
    /// from the environment and are not compared.
    pub fn matches(&self, actual: &Value, expected: &Value) -> bool {
        let (mut actual, mut expected) = (actual.clone(), expected.clone());
        for (names, added) in [(&self.add, true), (&self.remove, false)] {
            for (service, names) in names {
                for name in names {
                    let found = actual["services"][service]["environment"].get(name);
                    if found.is_some() != added {
                        return false;
                    }
                    for config in [&mut actual, &mut expected] {
                        let service = &mut config["services"][service];
                        if let Some(map) = service["environment"].as_object_mut() {
                            map.remove(name);
                            if map.is_empty() {
                                service.as_object_mut().map(|s| s.remove("environment"));
                            }
                        }
                    }
                }
            }
        }
        for config in [&mut actual, &mut expected] {
            for service in config["services"].as_object_mut().into_iter().flatten() {
                if service.1["environment"].is_null() {
                    service.1.as_object_mut().map(|s| s.remove("environment"));
                }
            }
        }
        actual == expected
    }
    /// The changes, for the journal's log line.
    pub fn summary(&self) -> Value {
        json!({"added":self.add,"removed":self.remove})
    }
}

pub(super) fn rebind(config: &mut Value, slots: &[Value]) -> Result<()> {
    let count = config["browser"]["networks"].as_array().map(Vec::len);
    if slots.len() != count.unwrap_or(0) + usize::from(config.get("code").is_some()) {
        return Err("browser_proxy_mapping".into());
    }
    if let Some(n) = count {
        config["browser"]["networks"] = json!(&slots[..n]);
    }
    if let Some(code) = config.get_mut("code") {
        code["egress"] = slots.last().ok_or("browser_proxy_mapping")?.clone();
    }
    Ok(())
}

pub(super) fn replace_images(
    source: &[u8],
    config: &Value,
    t: &Recipe,
    release: &Release<'_>,
) -> Result<(Vec<u8>, Value)> {
    let mut pairs = BTreeMap::new();
    let mut desired = config.clone();
    for s in &t.services {
        let before = config["services"][&s.name]["image"]
            .as_str()
            .ok_or("configuration_changed")?;
        let after = *release
            .images
            .get(s.app.as_str())
            .ok_or("release_incomplete")?;
        let (new, required, _) = pairs.entry(before).or_insert((after, 0usize, 0usize));
        if *new != after {
            return Err("configuration_ambiguous".into());
        }
        *required += 1;
        desired["services"][&s.name]["image"] = after.into();
    }
    Ok((crate::compose_file::replace_images(source, pairs)?, desired))
}
