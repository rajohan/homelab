use std::{
    env,
    error::Error,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn rc() -> Result<PathBuf> {
    let kits =
        PathBuf::from(env::var_os("ProgramFiles(x86)").ok_or("Windows SDK missing")?)
            .join("Windows Kits/10/bin");
    let mut versions: Vec<_> = fs::read_dir(kits)?
        .filter_map(|e| {
            let p = e.ok()?.path();
            let v = p
                .file_name()?
                .to_str()?
                .split('.')
                .map(str::parse::<u32>)
                .collect::<std::result::Result<Vec<_>, _>>()
                .ok()?;
            let executable = p.join("x64/rc.exe");
            (v.len() == 4 && executable.is_file()).then_some((v, executable))
        })
        .collect();
    versions.sort();
    versions
        .pop()
        .map(|(_, p)| p)
        .ok_or_else(|| "Windows SDK resource compiler missing".into())
}
fn watch(p: &Path) {
    println!("cargo:rerun-if-changed={}", p.display());
}
fn quoted(p: &Path) -> Result<String> {
    let p = p
        .to_str()
        .ok_or("Resource filename is not Unicode")?
        .replace('\\', "/");
    if p.contains(['"', '\r', '\n']) {
        return Err("Invalid resource filename".into());
    }
    Ok(format!("\"{p}\""))
}
fn main() -> Result<()> {
    println!("cargo:rerun-if-env-changed=HOMELAB_WINDOWS_WEB_ASSETS");
    if !cfg!(windows) || env::var("CARGO_CFG_TARGET_OS")? != "windows" {
        return Ok(());
    }
    let root = PathBuf::from(
        env::var_os("CARGO_MANIFEST_DIR").ok_or("Missing source directory")?,
    );
    let output =
        PathBuf::from(env::var_os("OUT_DIR").ok_or("Missing resource directory")?);
    let assets = env::var_os("HOMELAB_WINDOWS_WEB_ASSETS").map(PathBuf::from);
    let native = root.join("../../apps/mira/native/windows");
    let icon = root.join("../../packages/ui/src/assets/rajohan.ico");
    let template = native.join("version.rc.in");
    let manifest = native.join("app.manifest.in");
    for path in [&icon, &template, &manifest] {
        watch(path)
    }
    let version = env::var("CARGO_PKG_VERSION")?;
    let components = version
        .split('.')
        .map(str::parse::<u16>)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if components.len() != 3 {
        return Err("Expected stable three-part Windows version".into());
    }
    let version_rc = fs::read_to_string(&template)?
        .replace(
            "@VERSION_WORDS@",
            &format!("{},0", version.replace('.', ",")),
        )
        .replace("@VERSION@", &version);
    let app_manifest = output.join("app.manifest");
    fs::write(
        &app_manifest,
        fs::read_to_string(&manifest)?
            .replace("@ASSEMBLY_VERSION@", &format!("{version}.0")),
    )?;
    let common = format!(
        "#pragma code_page(65001)\n{version_rc}\n1 ICON {}\n1 24 {}\n",
        quoted(&icon)?,
        quoted(&app_manifest)?
    );
    let compiler = rc()?;
    let mut compiled = std::collections::HashMap::new();
    let mut names = Vec::new();
    if root.join("src/main.rs").is_file() {
        names.push(env::var("CARGO_PKG_NAME")?);
    }
    let bins = root.join("src/bin");
    if bins.is_dir() {
        watch(&bins);
        for file in fs::read_dir(bins)? {
            let file = file?.path();
            if file.extension().and_then(|e| e.to_str()) == Some("rs") {
                names.push(
                    file.file_stem()
                        .and_then(|n| n.to_str())
                        .ok_or("Invalid binary name")?
                        .to_owned(),
                );
            }
        }
    }
    for name in names.iter().map(String::as_str) {
        let ui = match (assets.as_ref(), name) {
            (Some(a), "desktop" | "consent") if a.join("desktopDialog").is_dir() => {
                Some(("desktopDialog", "dialog.css"))
            }
            (Some(a), "browser") if a.join("desktopBrowser").is_dir() => {
                Some(("desktopBrowser", "chrome.css"))
            }
            _ => None,
        };
        let key = ui.map_or("native", |(k, _)| k);
        if !compiled.contains_key(key) {
            let mut contents = common.clone();
            if let (Some((kind, css)), Some(assets)) = (ui, &assets) {
                let dir = assets.join(kind);
                for (id, file) in [(101, "index.html"), (102, "main.js"), (103, css)] {
                    let file = dir.join(file);
                    watch(&file);
                    if fs::metadata(&file)?.len() == 0 {
                        return Err("Empty WebView resource".into());
                    }
                    contents += &format!("{id} RCDATA {}\n", quoted(&file)?);
                }
            }
            let source = output.join(format!("{key}.rc"));
            let res = output.join(format!("{key}.res"));
            fs::write(&source, contents)?;
            let status = Command::new(&compiler)
                .arg("/nologo")
                .arg("/fo")
                .arg(&res)
                .arg(source)
                .status()?;
            if !status.success() {
                return Err(
                    format!("Windows SDK resource compiler returned {status}").into()
                );
            }
            compiled.insert(key, res);
        }
        println!(
            "cargo:rustc-link-arg-bin={name}={}",
            compiled[key].display()
        );
    }
    Ok(())
}
