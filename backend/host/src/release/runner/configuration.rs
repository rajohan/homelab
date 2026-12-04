use super::*;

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
