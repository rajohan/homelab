use super::*;
use serde_json::Value;
use std::io::{Read, Write};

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

/// A program its vendor ships as a Debian package on GitHub and in no APT repository,
/// so APT never offers a newer one. The package is checked against the digest GitHub
/// records for the release asset and against its own control fields before APT
/// installs it.
pub(super) async fn package(
    r: &Value,
    old: &str,
    new: &str,
    fetch: &Fetch<'_>,
) -> Result<Active> {
    let name = text(r, "package")?;
    let unit = text(r, "service")?;
    let repo = match name {
        "code-server" => "coder/code-server",
        _ => return Err("unsupported_native_provider".into()),
    };
    let query = ["--show", "--showformat=${Version}", name];
    let version = || software::run("/usr/bin/dpkg-query", &query, 30);
    if version().await? != old {
        return Err("native_version_changed".into());
    }
    let was = active(Some(unit)).await?;
    let arch = architecture().await?;
    let file = format!("{name}_{new}_{arch}.deb");
    let (url, digest) = fetch.github(repo, &format!("v{new}"), &file, None).await?;
    let tmp = tempfile::Builder::new()
        .prefix(".homelab-package-")
        .tempdir()?;
    let path = tmp.path().join(&file);
    let mut output = File::create_new(&path)?;
    if fetch.copy(&url, 512 << 20, &mut output).await? != digest {
        return Err("release_integrity_failed".into());
    }
    output.flush()?;
    drop(output);
    let deb = path.to_str().ok_or("invalid_native_directory")?;
    let fields = software::run(
        "/usr/bin/dpkg-deb",
        &["--field", deb, "Package", "Version", "Architecture"],
        30,
    )
    .await?;
    if fields != format!("Package: {name}\nVersion: {new}\nArchitecture: {arch}") {
        return Err("release_metadata_changed".into());
    }
    software::run(
        "/usr/bin/apt-get",
        &[
            "--yes",
            "--no-remove",
            "--no-install-recommends",
            "-o",
            "DPkg::Lock::Timeout=60",
            "install",
            deb,
        ],
        1200,
    )
    .await?;
    if version().await? != new {
        return Err("native_activation_failed".into());
    }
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
    let (installed, offered) = offer(dir, php, fetch).await?;
    if installed != old || stable(new)?[0] > stable(old)?[0].saturating_add(1) {
        return Err("nextcloud_version_changed".into());
    }
    // Nothing has changed yet. A version the server does not offer this installation may
    // still be on its way to it.
    let release = offered
        .filter(|r| r.version == new)
        .ok_or("invalid_nextcloud_upgrade")?;
    if status().await? != old {
        return Err("native_version_changed".into());
    }
    invoke(
        &runner,
        &[
            updater,
            "--no-interaction",
            "--no-backup",
            &format!("--url={}", release.archive),
            &format!("--signature={}", release.signature),
        ],
        1200,
    )
    .await?;
    if status().await? != new {
        return Err("native_activation_failed".into());
    }
    Ok(Active::Probe)
}

/// A release that Nextcloud's update server offers one installation.
pub(super) struct Release {
    /// The release as `x.y.z`.
    pub version: String,
    /// Its official archive, which the server lists for it.
    pub archive: String,
    /// The archive's signature, which the updater verifies.
    pub signature: String,
}

/// Asks Nextcloud's update server which release it offers the installation in `dir`, the
/// way Nextcloud itself asks: with the installed version and build from `version.php` and
/// the version of `php`. Nextcloud rolls a release out gradually, so the server can offer
/// a published release to some servers and not yet to others. An update installs only
/// what this answer offers, and the software inventory reports the same answer.
///
/// Returns the installed version as `x.y.z` and the offered release, `None` when the
/// server offers nothing. An offer without an updater release, the official archive or a
/// well-formed signature is refused as `invalid_nextcloud_feed`.
pub(super) async fn offer(
    dir: &Path,
    php: &str,
    fetch: &Fetch<'_>,
) -> Result<(String, Option<Release>)> {
    let version_file = dir.join("version.php");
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
    if !Regex::new(r"\A[0-9]+x[0-9]+x[0-9]+\z")?.is_match(&php_version) {
        return Err("nextcloud_version_changed".into());
    }
    let installed = prefix[..3].join(".");
    let mut url = url::Url::parse("https://updates.nextcloud.com/updater_server/")?;
    url.query_pairs_mut().append_pair(
        "version",
        &format!("{}xxxstablexx{build}x{php_version}", prefix.join("x")),
    );
    let body = String::from_utf8(fetch.bytes(url.as_str(), 1 << 20).await?)
        .map_err(|_| "invalid_nextcloud_feed")?;
    if body.contains("<!") {
        return Err("invalid_nextcloud_feed".into());
    }
    // The server answers an installation it offers nothing with an empty body.
    if body.trim().is_empty() {
        return Ok((installed, None));
    }
    let xml = roxmltree::Document::parse(&body).map_err(|_| "invalid_nextcloud_feed")?;
    let root = xml.root_element();
    let field = |name| {
        root.children()
            .find(|n| n.has_tag_name(name))
            .and_then(|n| n.text())
            .unwrap_or("")
    };
    if field("version").is_empty() {
        return Ok((installed, None));
    }
    let version = field("version")
        .split('.')
        .take(3)
        .collect::<Vec<_>>()
        .join(".");
    let archive =
        format!("https://download.nextcloud.com/server/releases/nextcloud-{version}.zip");
    let zip = root
        .children()
        .find(|n| n.has_tag_name("downloads"))
        .and_then(|n| n.children().find(|c| c.has_tag_name("zip")));
    let listed = field("url") == archive
        || zip.is_some_and(|z| {
            z.text() == Some(&archive) || z.children().any(|n| n.text() == Some(&archive))
        });
    let signature: String = field("signature")
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect();
    if stable(&version).is_err()
        || field("autoupdater") != "1"
        || !listed
        || !Regex::new(r"\A[A-Za-z0-9+/]{100,2000}={0,2}\z")?.is_match(&signature)
    {
        return Err("invalid_nextcloud_feed".into());
    }
    Ok((
        installed,
        Some(Release {
            version,
            archive,
            signature,
        }),
    ))
}
