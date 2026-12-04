use super::*;
use regex::Regex;
use std::sync::LazyLock;

static LOCAL_CODE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\.(?:py|pyc|js|mjs|cjs|jsx|ts|tsx|so|node)$|^/app(?:$|/(?:src|lib|dist|node_modules)(?:/|$))").expect("mount expression")
});

impl Recipe {
    pub(super) async fn docker_object(&self, args: &[&str]) -> Result<Value> {
        let mut rows: Vec<Value> =
            serde_json::from_str(&self.command("/usr/bin/docker", args).await?)?;
        if rows.len() != 1 {
            return Err("container_changed".into());
        }
        Ok(rows.remove(0))
    }
    pub(super) async fn container(&self, name: &str) -> Result<Value> {
        let names = self
            .command(
                "/usr/bin/docker",
                &[
                    "ps",
                    "--all",
                    "--quiet",
                    "--no-trunc",
                    "--filter",
                    &format!("label=com.docker.compose.project={}", self.project),
                    "--filter",
                    &format!("label=com.docker.compose.service={name}"),
                ],
            )
            .await?;
        let id = names.trim_end();
        if !hex(id, 64) {
            return Err("container_changed".into());
        }
        let data = self.docker_object(&["inspect", id]).await?;
        let labels = &data["Config"]["Labels"];
        if data["Id"] != id
            || labels["com.docker.compose.project"] != self.project
            || labels["com.docker.compose.service"] != name
        {
            return Err("container_changed".into());
        }
        for mount in data["Mounts"].as_array().ok_or("container_changed")? {
            let dest = mount["Destination"].as_str().ok_or("container_changed")?;
            let path = Path::new(dest);
            if !path.is_absolute()
                || path
                    .components()
                    .any(|s| s == std::path::Component::ParentDir)
                || LOCAL_CODE.is_match(dest.trim_end_matches('/'))
            {
                return Err("local_code_override".into());
            }
        }
        let immutable = data["Image"]
            .as_str()
            .filter(|s| image_id(s))
            .ok_or("container_changed")?;
        let image = self.docker_object(&["image", "inspect", immutable]).await?;
        if image["Id"] != immutable {
            return Err("container_changed".into());
        }
        let labels = &image["Config"]["Labels"];
        let schema = |key: &str| labels[key].as_str().filter(|s| hex(s, 64));
        let label = data["Name"]
            .as_str()
            .and_then(|s| s.strip_prefix('/'))
            .filter(|s| valid_name(s))
            .ok_or("container_changed")?;
        let running = data["State"]["Running"]
            .as_bool()
            .ok_or("container_changed")?;
        let health = &data["State"]["Health"]["Status"];
        if !health.is_null()
            && !matches!(health.as_str(), Some("healthy" | "unhealthy" | "starting"))
        {
            return Err("container_changed".into());
        }
        Ok(
            json!({"authSchema":schema("io.homelab.auth-schema"),"dashboardSchema":schema("io.homelab.dashboard-schema"),
          "id":id,"name":label,"imageId":immutable,"image":data["Config"]["Image"],"running":running,"health":health}),
        )
    }
    pub(super) async fn unit(&self, name: &str) -> Result<Value> {
        let output = self
            .command(
                "/usr/bin/systemctl",
                &[
                    "show",
                    name,
                    "--property=LoadState,ActiveState,InvocationID",
                ],
            )
            .await?;
        let values: BTreeMap<_, _> =
            output.lines().filter_map(|s| s.split_once('=')).collect();
        let active = values
            .get("ActiveState")
            .copied()
            .ok_or("service_unavailable")?;
        let invocation = values.get("InvocationID").copied().unwrap_or("");
        if values.get("LoadState") != Some(&"loaded")
            || !matches!(active, "active" | "inactive" | "failed")
            || !(hex(invocation, 32) || active != "active" && invocation.is_empty())
        {
            return Err("service_unavailable".into());
        }
        Ok(json!({"active":active,"invocation":invocation}))
    }
    pub(super) async fn image_identity(
        &self,
        reference: &str,
        release: &Release<'_>,
    ) -> Result<String> {
        let data = self.docker_object(&["image", "inspect", reference]).await?;
        let labels = &data["Config"]["Labels"];
        let id = data["Id"]
            .as_str()
            .filter(|s| image_id(s))
            .ok_or("image_verification")?;
        if data["Architecture"] != "amd64"
            || data["Os"] != "linux"
            || labels["org.opencontainers.image.version"] != release.value["version"]
            || labels["org.opencontainers.image.revision"] != release.value["revision"]
            || !labels["org.opencontainers.image.source"]
                .as_str()
                .is_some_and(|s| {
                    s.eq_ignore_ascii_case(&format!(
                        "https://github.com/{}",
                        release.repo
                    ))
                })
        {
            return Err("image_verification".into());
        }
        for (role, field, label) in [
            ("auth", "authSchema", "io.homelab.auth-schema"),
            (
                "dashboard",
                "dashboardSchema",
                "io.homelab.dashboard-schema",
            ),
            ("mira", "dashboardSchema", "io.homelab.dashboard-schema"),
        ] {
            if release.images.get(role) == Some(&reference)
                && release
                    .value
                    .get(field)
                    .is_some_and(|v| *v != labels[label])
            {
                return Err("image_verification".into());
            }
        }
        Ok(id.into())
    }
}
fn valid_name(s: &str) -> bool {
    (1..=200).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}
