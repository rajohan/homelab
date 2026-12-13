use super::*;

/// Auth refused its configuration, or it could not be checked. The reason names the
/// setting and what it must be, never its value.
#[derive(Debug)]
pub(super) struct Refused(pub Option<String>);
impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("auth_configuration")
    }
}
impl std::error::Error for Refused {}

/// Record only a recognized setting name and a short printable diagnostic from
/// Auth's `check-config` command. Other output stays on the host.
fn reason(output: &str) -> Option<String> {
    let reason = output
        .lines()
        .find_map(|line| line.strip_prefix("Invalid configuration: "))?;
    let (setting, _) = reason.split_once(' ')?;
    let named = setting == "HOMELAB_SIGNIN_WEB_DIST"
        || setting.strip_prefix("HOMELAB_AUTH_").is_some_and(|rest| {
            !rest.is_empty()
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        });
    (named && reason.len() <= 300 && reason.bytes().all(|b| (b' '..=b'~').contains(&b)))
        .then(|| reason.to_owned())
}

impl Recipe {
    /// Runs `check-config` in the release's Auth image for each Auth service, with the
    /// environment and bind mounts that Compose resolved for it, so a setting the new
    /// release would refuse stops the release before anything is stopped. Values reach
    /// Docker through its environment, never its arguments. The container has no
    /// network, capabilities or writable root file system and is removed afterwards.
    pub(super) async fn check_auth(
        &self,
        release: &Release<'_>,
        config: &Value,
    ) -> Result<()> {
        for service in self.services.iter().filter(|s| s.app == "auth") {
            let image = *release.images.get("auth").ok_or("release_incomplete")?;
            let resolved = &config["services"][&service.name];
            let mut args: Vec<String> = [
                "run",
                "--rm",
                "--pull=never",
                "--network=none",
                "--read-only",
                "--cap-drop=ALL",
                "--security-opt=no-new-privileges:true",
                "--entrypoint=homelab-auth",
            ]
            .map(str::to_owned)
            .into();
            let mut values = vec![];
            for (name, value) in resolved["environment"].as_object().into_iter().flatten()
            {
                let value = match value {
                    Value::Null => continue,
                    Value::String(value) => value,
                    _ => return Err(Refused(None).into()),
                };
                if name.is_empty()
                    || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    return Err(Refused(None).into());
                }
                args.push(format!("--env={name}"));
                // Compose prints each `$` of a value as `$$`.
                values.push((name, value.replace("$$", "$")));
            }
            for volume in resolved["volumes"].as_array().into_iter().flatten() {
                if volume["type"] != "bind" {
                    continue;
                }
                let [Some(source), Some(target)] = ["source", "target"].map(|key| {
                    volume[key].as_str().filter(|p| {
                        p.starts_with('/') && !p.contains([',', '"', '$', '\n'])
                    })
                }) else {
                    return Err(Refused(None).into());
                };
                args.push(format!(
                    "--mount=type=bind,source={source},target={target},readonly"
                ));
            }
            args.extend([image.to_owned(), "check-config".to_owned()]);
            let mut command =
                command::prepared("/usr/bin/docker", &args, true, Some(&self.directory))?;
            command.envs(values);
            let (status, output, _) =
                command::capture_command(command, None, Duration::from_secs(60))
                    .await
                    .map_err(|_| Refused(None))?;
            if !status.success() {
                return Err(Refused(reason(&output)).into());
            }
        }
        Ok(())
    }
}
