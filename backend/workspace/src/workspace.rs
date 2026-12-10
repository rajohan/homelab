mod archive;
mod retain;
mod snapshot;
mod tool;
use std::{
    error::Error,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const ROOT: &str = "/workspace/repo";
fn git(root: &Path) -> Command {
    let mut cmd = Command::new("/usr/bin/git");
    configure_git(&mut cmd, root);
    cmd
}
fn configure_git(cmd: &mut Command, root: &Path) {
    cmd.current_dir(root)
        .args([
            "--no-replace-objects",
            "--literal-pathspecs",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "credential.helper=",
            "-c",
            "protocol.file.allow=never",
            "-c",
            "http.followRedirects=false",
        ])
        .envs([
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_CONFIG_GLOBAL", "/dev/null"),
            ("GIT_TERMINAL_PROMPT", "0"),
        ])
        .stdin(Stdio::null());
}
fn check(cmd: &mut Command) -> Result<()> {
    if !cmd.stdout(Stdio::null()).status()?.success() {
        return Err("workspace command failed".into());
    }
    Ok(())
}
fn bootstrap(root: &Path, requested: &str) -> Result<()> {
    if requested != "refs/heads/main" && !homelab_workspace::commit_id(requested) {
        return Err("invalid checkout revision".into());
    }
    fs::create_dir(root)?;
    check(git(root).args(["init", "-q", "--template=", "."]))?;
    check(git(root).args([
        "remote",
        "add",
        "origin",
        "https://github.com/rajohan/homelab.git",
    ]))?;
    check(git(root).args([
        "fetch",
        "-q",
        "--depth=1",
        "--no-tags",
        "--no-recurse-submodules",
        "origin",
        requested,
    ]))?;
    check(git(root).args(["checkout", "-q", "--detach", "FETCH_HEAD"]))?;
    let output = git(root).args(["rev-parse", "HEAD"]).output()?;
    let commit = std::str::from_utf8(&output.stdout)?.trim_end();
    if !output.status.success()
        || !homelab_workspace::commit_id(commit)
        || requested != "refs/heads/main" && requested != commit
    {
        return Err("checkout revision changed".into());
    }
    check(
        Command::new("/usr/local/bin/bun")
            .args(["install", "--frozen-lockfile", "--ignore-scripts"])
            .current_dir(root)
            .stdin(Stdio::null()),
    )?;
    if root.join("Cargo.toml").is_file() {
        // Dependencies must be available before the broker disconnects the checkout.
        check(
            Command::new("cargo")
                .args(["fetch", "--locked"])
                .current_dir(root)
                .stdin(Stdio::null()),
        )?;
    }
    println!("{commit}");
    Ok(())
}
pub(super) fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let root = PathBuf::from(ROOT);
    match args.as_slice() {
        [op] if op == "bridge" => {
            homelab_workspace::bridge::serve_stdio().map_err(Into::into)
        }
        [op, tail @ ..] if op == "retain" => retain::run(tail),
        [op, rev] if op == "bootstrap" => bootstrap(&root, rev),
        [op, commit] if op == "snapshot" => snapshot::print(&root, commit),
        [op] if op == "save" => archive::save(&root),
        [op] if op == "tool" => tool::run(),
        [op] if op == "reap" => tool::reap(),
        [op] if op == "restore" => archive::restore(&root),
        [op] if op == "wait" => {
            io::copy(&mut io::stdin().lock().take(1), &mut io::sink())?;
            Ok(())
        }
        _ => Err("unknown workspace operation".into()),
    }
}
