use super::{Recipe, Result};
use crate::command;
use serde_json::Value;
use std::{collections::BTreeMap, time::Duration};

pub(super) use crate::software::run as shell;
pub(super) async fn docker(args: &[&str], timeout: u64) -> Result<String> {
    shell("/usr/bin/docker", args, timeout).await
}

pub(super) struct Compose<'a> {
    pub recipe: &'a Recipe,
    environment: BTreeMap<String, String>,
}
impl<'a> Compose<'a> {
    pub async fn load(recipe: &'a Recipe) -> Result<Self> {
        let mut environment = BTreeMap::new();
        if let Some(source) = &recipe.environment {
            let (program, args) = source
                .command
                .split_first()
                .ok_or("invalid_environment_recipe")?;
            let output = shell(
                program,
                &args.iter().map(String::as_str).collect::<Vec<_>>(),
                30,
            )
            .await?;
            if output.len() > 65536 {
                return Err("invalid_compose_environment".into());
            }
            let data: Value = serde_json::from_str(&output)?;
            for key in &source.variables {
                let value = data[key]
                    .as_str()
                    .filter(|v| !v.contains('\0') && v.len() <= 16384)
                    .ok_or("invalid_compose_environment")?;
                environment.insert(key.clone(), value.to_owned());
            }
            environment.insert("COMPOSE_DISABLE_ENV_FILE".into(), "1".into());
        }
        Ok(Self {
            recipe,
            environment,
        })
    }
    pub async fn run(&self, args: &[&str], timeout: u64) -> Result<String> {
        let r = self.recipe;
        let mut cmd = command::prepared(
            "/usr/bin/docker",
            [
                "compose",
                "--project-directory",
                r.directory.to_str().ok_or("invalid_directory")?,
                "--project-name",
                &r.project,
                "--file",
                r.file.to_str().ok_or("invalid_compose_file")?,
            ],
            false,
            None,
        )?;
        cmd.args(args).envs(&self.environment);
        let (status, out, _) =
            command::capture_command(cmd, None, Duration::from_secs(timeout)).await?;
        if !status.success() {
            return Err("compose_command_failed".into());
        }
        Ok(out.trim_end().into())
    }
    pub async fn config(&self) -> Result<Value> {
        Ok(serde_json::from_str(
            &self.run(&["config", "--format", "json"], 120).await?,
        )?)
    }
    pub async fn up(&self, service: &str, running: bool, force: bool) -> Result<()> {
        let mut args = vec![
            "up",
            "--detach",
            "--no-deps",
            "--no-build",
            "--pull",
            "never",
        ];
        if force {
            args.push("--force-recreate");
        }
        if running {
            args.extend(["--wait", "--wait-timeout", "120"])
        } else {
            args.push("--no-start")
        }
        args.push(service);
        self.run(&args, 180).await?;
        Ok(())
    }
}
