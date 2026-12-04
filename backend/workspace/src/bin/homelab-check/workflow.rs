use super::{
    Result,
    process::Commands,
    repository::{Checkout, GIT, OPTIONS},
};
use homelab_workspace::check::{
    ARTIFACT_BYTES, Artifact, Input, Outcome, REPOSITORY, Request,
};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{path::Path, time::Instant};

const BUN: &str = include_str!("../../../../../.bun-version");
const REVISION: &str = include_str!("../../../../../.bun-revision");

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Step {
    name: String,
    argv: Vec<String>,
    exit_code: i32,
    timed_out: bool,
    truncated: bool,
    milliseconds: u64,
}
struct Report {
    steps: Vec<Step>,
    files: Vec<Artifact>,
    log: String,
    cut: bool,
    patch: String,
}
impl Report {
    fn append(&mut self, text: &str) {
        // Logs become text attachments. Terminal control bytes from Git or a build
        // script must never invalidate the whole result, including the immutable diff.
        self.log.extend(
            text.chars()
                .filter(|c| !c.is_control() || matches!(c, '\n' | '\t' | '\r')),
        );
        if self.log.len() > 750_000 {
            self.cut = true;
            let mut offset = self.log.len() - 750_000;
            while !self.log.is_char_boundary(offset) {
                offset += 1;
            }
            self.log.drain(..offset);
        }
    }
    fn artifact(&mut self, name: &str, text: String) -> Result<()> {
        if text.len() > ARTIFACT_BYTES {
            return Err("The result artifact exceeds one MiB.".into());
        }
        self.files.push(Artifact {
            name: name.into(),
            text,
        });
        Ok(())
    }
    async fn step(
        &mut self,
        repo: &Checkout<'_>,
        label: &str,
        program: &str,
        args: &[&str],
        required: bool,
    ) -> Result<Vec<u8>> {
        let start = Instant::now();
        let out = repo.cmds.run(repo.root, program, args, &[], 65536).await?;
        let argv = std::iter::once(program)
            .chain(args.iter().copied())
            .map(str::to_owned)
            .collect();
        self.steps.push(Step {
            name: label.into(),
            argv,
            exit_code: out.code,
            timed_out: out.expired,
            truncated: out.truncated,
            milliseconds: start.elapsed().as_millis() as u64,
        });
        self.append(&format!(
            "\n--- {label} (exit {}) ---\n$ {program} {}\n",
            out.code,
            args.join(" ")
        ));
        self.append(&String::from_utf8_lossy(&out.stdout));
        self.append(&String::from_utf8_lossy(&out.stderr));
        if required && (out.code != 0 || out.expired) {
            return Err(format!("Failed: {label}").into());
        }
        Ok(out.stdout)
    }
    async fn git(
        &mut self,
        repo: &Checkout<'_>,
        label: &str,
        args: &[&str],
    ) -> Result<()> {
        self.step(repo, label, GIT, &[OPTIONS, args].concat(), true)
            .await?;
        Ok(())
    }
    async fn execute(
        &mut self,
        repo: &Checkout<'_>,
        input: &Input,
        work: &Path,
        platform: bool,
    ) -> Result<()> {
        let commit = input.request.commit();
        self.git(repo, "Initialize checkout", &["init", "--template="])
            .await?;
        self.git(
            repo,
            "Fetch exact public commit",
            &[
                "fetch",
                "--depth=1",
                "--no-tags",
                "--no-recurse-submodules",
                REPOSITORY,
                commit,
            ],
        )
        .await?;
        self.git(
            repo,
            "Select exact public commit",
            &["update-ref", "--no-deref", "HEAD", "FETCH_HEAD"],
        )
        .await?;
        if repo.revision(false).await? != commit {
            return Err("The checkout does not match the selected commit.".into());
        }
        if let Request::Sources { paths, .. } = &input.request {
            let (tree, files) = repo.sources(commit, paths).await?;
            self.artifact("source-tree.json", tree)?;
            self.artifact("source-files.json", files)?;
            return Ok(());
        }
        self.git(repo, "Load the exact base tree", &["read-tree", "HEAD"])
            .await?;
        if let Some(text) = &input.input {
            match &input.request {
                Request::Edits { .. } => repo.edits(commit, text.as_bytes()).await?,
                Request::Patch { .. } => repo.patch(text.as_bytes()).await?,
                Request::Sources { .. } => unreachable!(),
            }
        }
        self.patch = repo.diff().await?;
        let checked = repo.revision(true).await?;
        self.git(
            repo,
            "Check out the selected files",
            &["checkout-index", "--all"],
        )
        .await?;
        // Read only the selected regular pin files before running repository build scripts.
        for (file, expected) in [(".bun-version", BUN), (".bun-revision", REVISION)] {
            let path = repo.root.join(file);
            let meta = std::fs::symlink_metadata(&path)?;
            if !meta.is_file()
                || meta.len() > 128
                || std::fs::read_to_string(path)?.trim() != expected.trim()
            {
                return Err("The selected source requires another Bun version.".into());
            }
        }
        let rust = repo.root.join("Cargo.toml").is_file();
        let mut cmds = repo.cmds.clone();
        if platform {
            super::platform::prepare_bun(&mut cmds, work).await?;
            if rust {
                super::platform::prepare_rust(&mut cmds, work).await?;
            }
        }
        let checked_repo = Checkout {
            root: repo.root,
            cmds: &cmds,
        };
        let repo = &checked_repo;
        let version = self
            .step(
                repo,
                "Verify Bun revision",
                "bun",
                &["--no-env-file", "-e", "process.stdout.write(Bun.revision)"],
                true,
            )
            .await?;
        if version != REVISION.trim().as_bytes() {
            return Err(
                "The sandbox Bun binary does not match the selected source.".into()
            );
        }
        self.step(
            repo,
            "Install frozen dependencies",
            "bun",
            &["install", "--frozen-lockfile", "--ignore-scripts"],
            true,
        )
        .await?;
        let mut tasks = vec!["check"];
        if repo.root.join("apps/auth/drizzle.config.ts").is_file() {
            tasks.push("db:check:auth");
        }
        if repo.root.join("apps/dashboard/drizzle.config.ts").is_file() {
            tasks.push("db:check:dashboard");
        }
        tasks.push("build");
        for task in tasks {
            self.step(repo, task, "bun", &["run", task], false).await?;
        }
        if rust {
            for args in [
                &["fmt", "--all", "--", "--check"][..],
                &[
                    "clippy",
                    "--workspace",
                    "--all-targets",
                    "--locked",
                    "--",
                    "-D",
                    "warnings",
                ],
                &["build", "--workspace", "--locked"],
            ] {
                self.step(repo, &format!("cargo {}", args[0]), "cargo", args, false)
                    .await?;
            }
        }
        self.git(
            repo,
            "Verify tracked files unchanged by checks",
            &["diff", "--exit-code", "--no-ext-diff", "--no-textconv"],
        )
        .await?;
        if repo.revision(false).await? != commit || repo.revision(true).await? != checked
        {
            return Err("The checks changed the selected commit or staged tree.".into());
        }
        Ok(())
    }
}
pub(super) async fn run(input: &Input, work: &Path, platform: bool) -> Result<Outcome> {
    let cmds = Commands::new(work)?;
    let root = work.join("repo");
    let repo = Checkout {
        root: &root,
        cmds: &cmds,
    };
    let mut report = Report {
        steps: vec![],
        files: vec![],
        log: String::new(),
        cut: false,
        patch: String::new(),
    };
    let error = report
        .execute(&repo, input, work, platform)
        .await
        .err()
        .map(|e| e.to_string());
    let ok = error.is_none()
        && report
            .steps
            .iter()
            .all(|s| s.exit_code == 0 && !s.timed_out);
    let source = matches!(input.request, Request::Sources { .. });
    let selected = input.request.input();
    let normalized = (!report.patch.is_empty())
        .then(|| hex::encode(Sha256::digest(report.patch.as_bytes())));
    if !source {
        let text = if report.patch.is_empty() {
            if selected.is_some() {
                "# Normalized patch unavailable. See check-result.json.\n".into()
            } else {
                "# No patch supplied.\n".into()
            }
        } else {
            std::mem::take(&mut report.patch)
        };
        report.artifact("changes.txt", text)?;
    } else if !ok {
        for name in ["source-tree.json", "source-files.json"] {
            if !report.files.iter().any(|f| f.name == name) {
                report.artifact(name,format!("{}\n",json!({"commit":input.request.commit(),"complete":false,"error":"Source inspection did not complete."})))?;
            }
        }
    }
    let log = if report.log.is_empty() {
        "No subprocess output.\n".into()
    } else {
        std::mem::take(&mut report.log)
    };
    report.artifact("check-log.txt", log)?;
    let result = json!({"profile":3,"repository":REPOSITORY,"commit":input.request.commit(),"bun":BUN.trim(),"ok":ok,"failure":error,
        "logTruncated":report.cut || report.steps.iter().any(|s|s.truncated),"inputPatchSha256":selected.filter(|v|v.0=="changes.txt").map(|v|v.1),
        "inputEditsSha256":selected.filter(|v|v.0=="edits.json").map(|v|v.1),"normalizedPatchSha256":normalized,"steps":report.steps,"trust":"untrusted_sandbox_result",
        "scope":if source{"Source inspection only; no installation, repository checks or execution."}else{"Repository checks only; no image builds, deployment or GitHub writes."}});
    report.artifact(
        "check-result.json",
        format!("{}\n", serde_json::to_string_pretty(&result)?),
    )?;
    let outcome = Outcome {
        exit_code: if ok { 0 } else { 1 },
        files: report.files,
    };
    outcome.validate(&input.request)?;
    Ok(outcome)
}
