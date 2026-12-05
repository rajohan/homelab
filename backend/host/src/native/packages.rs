use super::*;
use serde_json::Value;
use std::io::{Read, Write};

pub(super) async fn openclaw(r: &Value, old: &str, new: &str) -> Result<Active> {
    let cmd: Vec<String> = serde_json::from_value(r["command"].clone())?;
    let unit = text(r, "service")?;
    if version_output(&invoke(&cmd, &["--version"], 30).await?)? != old {
        return Err("native_version_changed".into());
    }
    let was = active(Some(unit)).await?;
    if was == Active::Running {
        software::run("/usr/bin/systemctl", &["stop", unit], 120)
            .await
            .map_err(|_| "openclaw_stop_failed")?;
    }
    if active(Some(unit))
        .await
        .map_err(|_| "openclaw_stop_failed")?
        != Active::Stopped
    {
        return Err("openclaw_stop_failed".into());
    }
    invoke(
        &cmd,
        &["update", "--tag", new, "--yes", "--no-restart"],
        1200,
    )
    .await
    .map_err(|_| "openclaw_update_failed")?;
    if invoke(&cmd, &["--version"], 30)
        .await
        .and_then(|out| version_output(&out))
        .as_deref()
        .ok()
        != Some(new)
    {
        return Err("openclaw_update_failed".into());
    }
    if was == Active::Running {
        software::run("/usr/bin/systemctl", &["start", unit], 120).await?;
    }
    if active(Some(unit)).await? != was {
        return Err("openclaw_activation_failed".into());
    }
    Ok(was)
}
fn small(path: &Path, size: usize) -> Result<String> {
    let mut value = String::new();
    File::open(path)?
        .take(size as u64 + 1)
        .read_to_string(&mut value)?;
    if value.len() > size {
        return Err("native_file_too_large".into());
    }
    Ok(value)
}
async fn codex_version(
    manifest: &Path,
    base: &[String],
    bin: &str,
    expected: &str,
) -> Result<()> {
    let package: Value = serde_json::from_str(&small(manifest, 1_048_576)?)?;
    if package["name"] != "@openai/codex"
        || package["version"] != expected
        || version_output(&invoke(base, &[bin, "--version"], 30).await?)? != expected
    {
        return Err("codex_version_changed".into());
    }
    Ok(())
}
#[cfg(unix)]
fn npm_dir(root: &Path, manifest: &Path, id: u32, gid: u32) -> Result<tempfile::TempDir> {
    use std::os::unix::fs::{MetadataExt, chown};
    if root.metadata()?.uid() != id || manifest.metadata()?.uid() != id {
        return Err("native_installation_owner".into());
    }
    let temp = tempfile::Builder::new()
        .prefix(".homelab-npm-")
        .tempdir_in(root)?;
    chown(temp.path(), Some(id), Some(gid))?;
    Ok(temp)
}
#[cfg(not(unix))]
fn npm_dir(_: &Path, _: &Path, _: u32, _: u32) -> Result<tempfile::TempDir> {
    Err("native_install_requires_linux".into())
}

pub(super) async fn codex(r: &Value, old: &str, new: &str) -> Result<Active> {
    let prefix = text(r, "prefix")?;
    let user = text(r, "user")?;
    let root = Path::new(prefix);
    let _lock = lock(root)?;
    let path = root.join("lib/node_modules/@openai/codex/package.json");
    let manifest = canonical(path.to_str().ok_or("invalid_native_directory")?)?;
    let base = vec![
        "/usr/sbin/runuser".into(),
        "-u".into(),
        user.into(),
        "--".into(),
        text(r, "node")?.into(),
    ];
    let bin = root.join("lib/node_modules/@openai/codex/bin/codex.js");
    let bin = bin.to_str().ok_or("invalid_native_executable")?;
    let uid = software::run("/usr/bin/id", &["-u", user], 15)
        .await?
        .parse()?;
    let gid = software::run("/usr/bin/id", &["-g", user], 15)
        .await?
        .parse()?;
    codex_version(manifest, &base, bin, old).await?;
    let temp = npm_dir(root, manifest, uid, gid)?;
    invoke(
        &base,
        &[
            text(r, "npm")?,
            "install",
            "--global",
            "--prefix",
            prefix,
            "--cache",
            temp.path().to_str().ok_or("invalid_native_directory")?,
            "--registry=https://registry.npmjs.org",
            "--ignore-scripts",
            "--no-audit",
            "--no-fund",
            "--logs-max=0",
            &format!("@openai/codex@{new}"),
        ],
        1200,
    )
    .await?;
    codex_version(manifest, &base, bin, new).await?;
    Ok(Active::NoService)
}

pub(super) async fn exporter(
    r: &Value,
    old: &str,
    new: &str,
    fetch: &Fetch<'_>,
) -> Result<Active> {
    let dir = Path::new(text(r, "directory")?);
    let unit = text(r, "service")?;
    crate::files::directory(dir, false)?;
    let _lock = lock(dir)?;
    let python = dir.join("bin/python");
    let program = python.to_str().ok_or("invalid_native_directory")?;
    let version = || {
        software::run(
            program,
            &[
                "-I",
                "-c",
                "import importlib.metadata; print(importlib.metadata.version('prometheus-pve-exporter'))",
            ],
            30,
        )
    };
    if version().await? != old {
        return Err("native_version_changed".into());
    }
    let was = active(Some(unit)).await?;
    let name = "prometheus-pve-exporter";
    let file = format!("prometheus_pve_exporter-{new}-py3-none-any.whl");
    let meta = fetch
        .json(&format!("https://pypi.org/pypi/{name}/{new}/json"))
        .await?;
    if meta["info"]["name"] != name || meta["info"]["version"] != new {
        return Err("release_metadata_changed".into());
    }
    let mut assets = meta["urls"]
        .as_array()
        .ok_or("missing_python_wheel")?
        .iter()
        .filter(|a| a["filename"] == file && a["yanked"] == false);
    let asset = assets.next().ok_or("missing_python_wheel")?;
    let url = url::Url::parse(text(asset, "url")?)?;
    if assets.next().is_some()
        || url.host_str() != Some("files.pythonhosted.org")
        || url.path_segments().and_then(|mut p| p.next_back()) != Some(&file)
    {
        return Err("unexpected_release_origin".into());
    }
    let tmp = tempfile::Builder::new()
        .prefix(".homelab-python-")
        .tempdir_in(dir)?;
    let wheel = tmp.path().join(&file);
    let mut output = File::create_new(&wheel)?;
    if fetch.copy(url.as_str(), 10 << 20, &mut output).await?
        != asset["digests"]["sha256"]
    {
        return Err("release_integrity_failed".into());
    }
    output.flush()?;
    drop(output);
    let pip = [
        program,
        "-I",
        "-m",
        "pip",
        "--isolated",
        "--disable-pip-version-check",
        "--no-cache-dir",
    ]
    .map(String::from);
    let mut install = pip.to_vec();
    install.extend(
        ["install", "--quiet", "--no-index", "--only-binary=:all:"].map(String::from),
    );
    let wheel = wheel.to_str().ok_or("invalid_native_directory")?;
    let plan: Value = serde_json::from_str(
        &invoke(&install, &["--dry-run", "--report", "-", wheel], 120).await?,
    )?;
    let changes = plan["install"]
        .as_array()
        .ok_or("python_dependency_plan_changed")?;
    if changes.len() != 1
        || changes[0]["metadata"]["name"] != name
        || changes[0]["metadata"]["version"] != new
        || version().await? != old
        || active(Some(unit)).await? != was
    {
        return Err("python_dependency_plan_changed".into());
    }
    invoke(&install, &["--no-deps", wheel], 1200).await?;
    if version().await? != new {
        return Err("native_activation_failed".into());
    }
    invoke(&pip, &["check"], 120).await?;
    if was == Active::Running {
        software::run("/usr/bin/systemctl", &["restart", unit], 120).await?;
    }
    if active(Some(unit)).await? != was {
        return Err("native_activation_failed".into());
    }
    Ok(was)
}

pub(super) async fn nextcloud(
    r: &Value,
    old: &str,
    new: &str,
    fetch: &Fetch<'_>,
) -> Result<Active> {
    let dir = Path::new(text(r, "directory")?);
    let _lock = lock(dir)?;
    let user = text(r, "user")?;
    let php = text(r, "php")?;
    let version_file = dir.join("version.php");
    let updater = dir.join("updater/updater.phar");
    let updater = canonical(updater.to_str().ok_or("invalid_native_directory")?)?
        .to_str()
        .unwrap();
    let runner = ["/usr/sbin/runuser", "-u", user, "--", php].map(String::from);
    let mut occ = runner.to_vec();
    occ.push(
        dir.join("occ")
            .to_str()
            .ok_or("invalid_native_directory")?
            .into(),
    );
    let status = async || -> Result<String> {
        let row: Value =
            serde_json::from_str(&invoke(&occ, &["status", "--output=json"], 60).await?)?;
        if row["installed"] != true
            || row["maintenance"] != false
            || row["needsDbUpgrade"] != false
        {
            return Err("nextcloud_requires_recovery".into());
        }
        Ok(text(&row, "versionstring")?.into())
    };
    let help = invoke(&runner, &[updater, "--help"], 30).await?;
    for option in ["url", "signature", "no-backup", "no-interaction"] {
        if !Regex::new(&format!(
            r"(?m)^\s+(?:-[a-zA-Z],\s*)?--{option}(?:\[?=|\s|$)"
        ))?
        .is_match(&help)
        {
            return Err("nextcloud_exact_update_unavailable".into());
        }
    }
    if status().await? != old {
        return Err("native_version_changed".into());
    }
    let integrity: Value = serde_json::from_str(
        &invoke(&occ, &["integrity:check-core", "--output=json"], 120).await?,
    )?;
    if integrity != json!({}) && integrity != json!([]) {
        return Err("nextcloud_integrity_changed".into());
    }
    let data = invoke(&occ, &["config:system:get", "datadirectory"], 30).await?;
    let update = invoke(
        &occ,
        &[
            "config:system:get",
            "updatedirectory",
            &format!("--default-value={data}"),
        ],
        30,
    )
    .await?;
    let instance = invoke(&occ, &["config:system:get", "instanceid"], 30).await?;
    if instance.is_empty()
        || !instance
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        || !Path::new(&update).is_absolute()
        || Path::new(&update)
            .join(format!("updater-{instance}/.step"))
            .try_exists()?
    {
        return Err("nextcloud_requires_recovery".into());
    }
    let file = small(
        canonical(version_file.to_str().ok_or("invalid_native_directory")?)?,
        1 << 20,
    )?;
    let re = Regex::new(
        r"\$OC_Version\s*=\s*array\(([0-9]+),\s*([0-9]+),\s*([0-9]+),\s*([0-9]+)\)",
    )?;
    let ver = re.captures(&file).ok_or("nextcloud_version_unknown")?;
    let prefix = ver
        .iter()
        .skip(1)
        .flatten()
        .map(|v| v.as_str())
        .collect::<Vec<_>>();
    let build = Regex::new(r"\$OC_Build\s*=\s*'([^']*)'")?
        .captures(&file)
        .ok_or("nextcloud_version_unknown")?[1]
        .to_owned();
    let php_version = software::run(
        php,
        &[
            "-r",
            "echo PHP_MAJOR_VERSION.'x'.PHP_MINOR_VERSION.'x'.PHP_RELEASE_VERSION;",
        ],
        15,
    )
    .await?;
    if prefix[..3].join(".") != old
        || stable(new)?[0] > stable(old)?[0].saturating_add(1)
        || !Regex::new(r"\A[0-9]+x[0-9]+x[0-9]+\z")?.is_match(&php_version)
    {
        return Err("nextcloud_version_changed".into());
    }
    let mut url = url::Url::parse("https://updates.nextcloud.com/updater_server/")?;
    url.query_pairs_mut().append_pair(
        "version",
        &format!("{}xxxstablexx{build}x{php_version}", prefix.join("x")),
    );
    let body = String::from_utf8(fetch.bytes(url.as_str(), 1 << 20).await?)?;
    if body.contains("<!") {
        return Err("invalid_nextcloud_feed".into());
    }
    let xml = roxmltree::Document::parse(&body)?;
    let root = xml.root_element();
    let field = |name| {
        root.children()
            .find(|n| n.has_tag_name(name))
            .and_then(|n| n.text())
            .unwrap_or("")
    };
    let archive =
        format!("https://download.nextcloud.com/server/releases/nextcloud-{new}.zip");
    let zip = root
        .children()
        .find(|n| n.has_tag_name("downloads"))
        .and_then(|n| n.children().find(|c| c.has_tag_name("zip")));
    let offered = field("url") == archive
        || zip.is_some_and(|z| {
            z.text() == Some(&archive) || z.children().any(|n| n.text() == Some(&archive))
        });
    let signature: String = field("signature")
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect();
    if field("version")
        .split('.')
        .take(3)
        .collect::<Vec<_>>()
        .join(".")
        != new
        || field("autoupdater") != "1"
        || !offered
        || !Regex::new(r"\A[A-Za-z0-9+/]{100,2000}={0,2}\z")?.is_match(&signature)
        || status().await? != old
    {
        return Err("invalid_nextcloud_upgrade".into());
    }
    invoke(
        &runner,
        &[
            updater,
            "--no-interaction",
            "--no-backup",
            &format!("--url={archive}"),
            &format!("--signature={signature}"),
        ],
        1200,
    )
    .await?;
    if status().await? != new {
        return Err("native_activation_failed".into());
    }
    Ok(Active::Probe)
}
