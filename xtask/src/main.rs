#[cfg(feature = "runtime")]
mod contracts;
#[cfg(feature = "dev")]
mod dev;
mod linux;
#[cfg(any(feature = "runtime", feature = "windows-build"))]
#[path = "../../backend/versions/src/product.rs"]
pub mod product;
#[cfg(feature = "runtime")]
mod site;
#[cfg(feature = "runtime")]
mod skills;
#[cfg(feature = "runtime")]
#[path = "../../backend/src/ops/source_pin.rs"]
mod source_pin;
mod web;
#[cfg(feature = "windows-build")]
mod windows;

use std::{
    env,
    error::Error,
    path::Path,
    process::{Command, ExitCode},
};

#[cfg(feature = "runtime")]
use std::fs;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn bun() -> Command {
    // Use the same executable that launched the package script.
    let launcher = env::var_os("npm_execpath").filter(|value| {
        let path = Path::new(value);
        path.is_absolute() && path.file_stem().is_some_and(|name| name == "bun")
    });
    Command::new(launcher.unwrap_or_else(|| "bun".into()))
}

fn command(command: &mut Command) -> Result {
    let status = command.status()?;
    if !status.success() {
        return Err(format!(
            "{} exited with {status}",
            command.get_program().to_string_lossy()
        )
        .into());
    }
    Ok(())
}

#[cfg(feature = "runtime")]
fn check_bun() -> Result<String> {
    let version = fs::read_to_string(".bun-version")?;
    let revision = fs::read_to_string(".bun-revision")?;
    let expected = format!("{} {}", version.trim(), revision.trim());
    let actual = bun()
        .args(["--no-env-file", "-p", "Bun.version + ' ' + Bun.revision"])
        .output()?;
    if actual.status.success() && String::from_utf8(actual.stdout)?.trim() == expected {
        Ok(version.trim().to_owned())
    } else {
        Err(format!("Install the pinned Bun build {expected}.").into())
    }
}

/// Install the repository's Git hooks in this checkout. Git never takes hooks from a
/// clone, so besides `setup`, which requires them, every other command installs them
/// when the checkout has none: the first build, lint or preview does it.
#[cfg(feature = "runtime")]
fn hooks(required: bool) -> Result {
    // This is lefthook's installed upstream launcher; it selects its native binary.
    const LAUNCHER: &str = "node_modules/lefthook/bin/index.js";
    let git = |args: &[&str]| {
        let output = Command::new("git").args(args).output().ok()?;
        let text = String::from_utf8(output.stdout).ok()?;
        output.status.success().then(|| text.trim().to_owned())
    };
    let own = match git(&["rev-parse", "--show-toplevel"]) {
        Some(top) => fs::canonicalize(top)? == env::current_dir()?.canonicalize()?,
        None => false,
    };
    if !own {
        if required {
            println!(
                "This folder is not its own Git checkout; Git hooks were not installed."
            );
        }
        return Ok(());
    }
    if !required {
        // A hook that is already there stays, also one that is not this repository's.
        let hook = git(&["rev-parse", "--git-path", "hooks/pre-commit"]);
        if env::var_os("CI").is_some()
            || hook.is_none_or(|hook| Path::new(&hook).exists())
            || !Path::new(LAUNCHER).exists()
        {
            return Ok(());
        }
    }
    // The command's own output must stay what its caller expects.
    let installed = bun()
        .args(["--no-env-file", LAUNCHER, "install"])
        .stdout(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    match (installed, required) {
        (false, true) => return Err("Could not install repository hooks.".into()),
        (false, false) => {
            eprintln!("Could not install this checkout's Git hooks. Run bun run setup.");
        }
        (true, false) => eprintln!("Installed this checkout's Git hooks."),
        (true, true) => {}
    }
    Ok(())
}

#[cfg(feature = "runtime")]
fn lint(args: &[String]) -> Result {
    command(
        bun()
            .args(["lint", "--no-script", "--deny-warnings"])
            .args(args),
    )
}

#[cfg(feature = "runtime")]
fn check() -> Result {
    use serde_json::Value;
    let package: Value = serde_json::from_slice(&fs::read("package.json")?)?;
    let releases: Value =
        serde_json::from_slice(&fs::read(".release-please-manifest.json")?)?;
    if package["version"] != env!("CARGO_PKG_VERSION")
        || releases["."] != package["version"]
        || product::parse(env!("CARGO_PKG_VERSION")).is_none()
    {
        return Err(
            "Cargo, package.json and Release Please must agree on a supported Homelab version."
                .into(),
        );
    }
    let version = check_bun()?;
    if package["engines"]["bun"] != version
        || package["packageManager"] != format!("bun@{version}")
    {
        return Err(
            "Keep engines.bun and packageManager in sync with .bun-version.".into(),
        );
    }
    let pins = package["config"]["windows"]
        .as_object()
        .ok_or("Missing Windows source dependency configuration.")?;
    for (name, value) in pins {
        let pin: source_pin::Pin = serde_json::from_value(value.clone())?;
        pin.validate()
            .map_err(|err| format!("windows.{name}: {err}"))?;
    }
    let index = serde_json::from_str(source_pin::HUB_INDEX)?;
    let (_, digest) =
        source_pin::hub_release(&index).ok_or("Invalid CrowdSec Hub pin.")?;
    let rule = std::fs::read(
        "backend/host/files/edge/etc/crowdsec/hub/scenarios/crowdsecurity/http-generic-bf.yaml",
    )?;
    if hex::encode(<sha2::Sha256 as sha2::Digest>::digest(rule)) != digest {
        return Err("The packaged CrowdSec scenario differs from its Hub digest.".into());
    }
    site::check()?;
    skills::run(&["verify".into()])?;
    command(bun().args(["fmt", "--no-script", "--check"]))?;
    lint(&[])?;
    for config in ["tsconfig.browser.json", "tsconfig.tooling.json"] {
        command(bun().args([
            "--no-env-file",
            "node_modules/typescript/bin/tsc",
            "-p",
            config,
            "--noEmit",
        ]))?;
    }
    Ok(())
}

#[cfg(feature = "runtime")]
fn build(apps: &[String]) -> Result {
    let defaults = ["auth".into(), "dashboard".into(), "mira".into()];
    let apps = if apps.is_empty() { &defaults } else { apps };
    if apps
        .iter()
        .any(|app| !matches!(app.as_str(), "auth" | "dashboard" | "mira"))
    {
        return Err("Use build [auth | dashboard | mira].".into());
    }
    for app in apps {
        let base = fs::canonicalize("apps")?;
        let project = base.join(app);
        let out = project.join("dist");
        if fs::canonicalize(&project)? != project || out.is_symlink() {
            return Err("Refusing to clean a redirected build directory.".into());
        }
        if out.try_exists()? {
            fs::remove_dir_all(&out)?;
        }
        match app.as_str() {
            "auth" => web::build_auth(&out.join("web"))?,
            "dashboard" => web::build_dashboard()?,
            "mira" => skills::run(&[
                "runtime".into(),
                out.join("runtime")
                    .to_str()
                    .ok_or("Invalid runtime path.")?
                    .into(),
            ])?,
            _ => unreachable!(),
        }
    }
    Ok(())
}

fn run() -> Result {
    let args: Vec<String> = env::args().skip(1).collect();
    let (name, args) = args
        .split_first()
        .ok_or("Specify a Homelab build or development command.")?;
    #[cfg(feature = "runtime")]
    if name != "setup"
        && let Err(err) = hooks(false)
    {
        eprintln!("Git hooks were not checked: {err}");
    }
    match name.as_str() {
        #[cfg(feature = "dev")]
        "dev" => dev::run(args),
        #[cfg(feature = "dev")]
        "preview" if args.is_empty() => dev::gallery::run(),
        #[cfg(feature = "dev")]
        "dev-services" => dev::services(args),
        #[cfg(feature = "dev")]
        "setup" => dev::setup(args),
        #[cfg(feature = "windows-build")]
        "windows" => windows::run(args),
        #[cfg(feature = "runtime")]
        "lint" => {
            check_bun()?;
            lint(args)
        }
        #[cfg(feature = "runtime")]
        "contracts" => contracts::run(args),
        #[cfg(feature = "runtime")]
        "check" if args.is_empty() => check(),
        #[cfg(feature = "runtime")]
        "build" => build(args),
        #[cfg(feature = "runtime")]
        "skills" => skills::run(args),
        "linux" => linux::run(args),
        "web" => match args {
            [app] if app == "dashboard" => web::build_dashboard(),
            [app,out] if app == "auth" => web::build_auth(Path::new(out)),
            [app,out] => web::desktop(app,Path::new(out)),
            _ => Err("Use web dashboard, web auth DIR, or web desktopDialog|desktopBrowser DIR.".into()),
        },
        _ => Err(format!("Unknown or unavailable Homelab command: {name}").into())
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}
