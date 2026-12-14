use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    error::Error,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Stdio,
};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

pub(super) fn compile(
    target: &str,
    output: &Path,
    entry: Value,
    parameters: Value,
) -> Result {
    fs::create_dir_all(output)?;
    let mut compiler = crate::bun()
        .arg("--no-env-file")
        .arg("rspack.config.ts")
        .stdin(Stdio::piped())
        .spawn()?;
    let input = compiler.stdin.take().ok_or("Missing compiler input.")?;
    let report = serde_json::to_writer(
        input,
        &json!({
            "target":target, "output":std::path::absolute(output)?, "entry":entry,
            "parameters":parameters,
        }),
    );
    let status = compiler.wait()?;
    report?;
    if !status.success() {
        return Err(format!("Rspack failed for {target} ({status}).").into());
    }
    Ok(())
}

fn asset(output: &Path, source: &Path) -> Result<String> {
    let bytes = fs::read(source)?;
    let stem = source
        .file_stem()
        .and_then(|x| x.to_str())
        .ok_or("Missing asset name.")?;
    let ext = source
        .extension()
        .and_then(|x| x.to_str())
        .ok_or("Missing asset extension.")?;
    let digest = hex::encode(Sha256::digest(&bytes));
    let name = format!("assets/{stem}-{}.{ext}", &digest[..16]);
    fs::write(output.join(&name), bytes)?;
    Ok(format!("/{name}"))
}

fn page(app: &str, out: &Path) -> Result {
    let ui = PathBuf::from("apps").join(app).join("src");
    let shared = Path::new("packages/ui/src/assets");
    fs::create_dir_all(out.join("assets"))?;
    let icon = shared.join("rajohan.svg");
    let mut values = json!({"icon":asset(out,&icon)?});
    if app == "dashboard" {
        fs::copy(&icon, out.join("app-icon.svg"))?;
        values["manifest"] = asset(out, &ui.join("manifest.webmanifest"))?.into();
        values["touchIcon"] = asset(out, &shared.join("rajohan-180.png"))?.into();
    }
    compile(
        app,
        out,
        json!({"main": std::path::absolute(ui.join("browser/main.tsx"))?}),
        values,
    )
}

pub fn build_dashboard() -> Result {
    let out = Path::new("apps/dashboard/dist/web");
    page("dashboard", out)?;
    fs::write(out.join(".homelab-browser-build"), "homelab-dashboard\n")?;
    Ok(())
}

pub fn build_auth(out: &Path) -> Result {
    page("auth", out)?;
    // The generated renderer resolves React from this checkout's node_modules.
    let cache = Path::new(".cache");
    fs::create_dir_all(cache)?;
    let scratch = tempfile::tempdir_in(cache)?;
    let source = std::path::absolute("apps/auth/src/presentation/logout")?;
    compile(
        "logout",
        scratch.path(),
        json!({"presentation":source.join("render.ts"), "logout":source.join("logout.css")}),
        Value::Null,
    )?;
    let mut renderer = crate::bun()
        .arg("--no-env-file")
        .arg(scratch.path().join("presentation.cjs"))
        .stdin(fs::File::open(scratch.path().join("logout.css"))?)
        .stdout(Stdio::piped())
        .spawn()?;
    let mut documents = tempfile::NamedTempFile::new_in(out)?;
    std::io::copy(
        &mut renderer.stdout.take().ok_or("Missing logout documents.")?,
        documents.as_file_mut(),
    )?;
    if !renderer.wait()?.success() {
        return Err("Could not render the React sign-out pages.".into());
    }
    documents.flush()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // The builder and the Auth service run as different users.
        documents
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o644))?;
    }
    documents.persist(out.join("logout.json"))?;
    Ok(())
}

pub fn desktop(name: &str, output: &Path) -> Result {
    let css = match name {
        "desktopDialog" => "dialog.css",
        "desktopBrowser" => "chrome.css",
        _ => return Err("Unknown desktop web surface.".into()),
    };
    let src = std::path::absolute(Path::new("apps/dashboard/src/browser").join(name))?;
    compile(
        "desktop",
        output,
        json!({"main":[src.join(css),src.join("main.tsx")]}),
        json!({"css":css}),
    )
}
