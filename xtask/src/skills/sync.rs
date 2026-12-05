use super::{
    BUNDLE, MAX_BYTES, MAX_FILE, Package, Pin, Result, hex, pins, source, valid_path,
    validate, verify,
};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::Write,
    path::Path,
    process::Stdio,
    time::Duration,
};
use tempfile::{Builder, tempdir};
use tokio::{io::AsyncReadExt, process::Command, time::timeout};

async fn git(directory: &Path, args: &[&str], limit: usize) -> Result<Vec<u8>> {
    let mut command = Command::new("git");
    command
        .env_clear()
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_TERMINAL_PROMPT", "0")
        .args([
            "-c",
            "protocol.allow=never",
            "-c",
            "protocol.https.allow=always",
        ])
        .current_dir(directory)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .kill_on_drop(true);
    for key in [
        "PATH",
        "SystemRoot",
        "WINDIR",
        "TEMP",
        "TMP",
        "TMPDIR",
        "SSL_CERT_FILE",
        "HTTPS_PROXY",
        "NO_PROXY",
    ] {
        if let Some(value) = env::var_os(key) {
            command.env(key, value);
        }
    }
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    let mut child = command.spawn()?;
    let mut pipe = child
        .stdout
        .take()
        .ok_or("Git did not expose stdout.")?
        .take((limit + 1) as u64);
    let read = async {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes).await?;
        if bytes.len() > limit {
            return Err("Git output exceeded its expected size.".into());
        }
        if !child.wait().await?.success() {
            return Err(format!("Git {} failed for pinned skill source.", args[0]).into());
        }
        Ok(bytes)
    };
    timeout(Duration::from_secs(120), read).await?
}

async fn fetch(pin: &Pin) -> Result<BTreeMap<String, String>> {
    let temporary = tempdir()?;
    let directory = temporary.path();
    git(directory, &["init", "--quiet", "--template="], 2048).await?;
    let url = format!("https://github.com/{}.git", pin.update.repository);
    git(
        directory,
        &[
            "fetch",
            "--quiet",
            "--depth=1",
            "--no-tags",
            &url,
            &pin.revision,
        ],
        2048,
    )
    .await?;
    if std::str::from_utf8(&git(directory, &["rev-parse", "FETCH_HEAD"], 128).await?)?
        .trim()
        != pin.revision
    {
        return Err("Git returned a different commit from the source pin.".into());
    }
    let tree = git(
        directory,
        &["ls-tree", "-r", "-z", "-l", "--full-tree", &pin.revision],
        MAX_BYTES,
    )
    .await?;
    let mut files = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut total = 0;
    for record in tree.split(|b| *b == 0).filter(|s| !s.is_empty()) {
        let (header, path) = std::str::from_utf8(record)?
            .split_once('\t')
            .ok_or("Invalid Git tree record.")?;
        let roots: Vec<_> = pin
            .include
            .iter()
            .filter(|root| {
                path == root.as_str()
                    || path
                        .strip_prefix(root.as_str())
                        .is_some_and(|s| s.starts_with('/'))
            })
            .collect();
        if roots.is_empty() {
            continue;
        }
        let fields: Vec<_> = header.split_ascii_whitespace().collect();
        if fields.len() != 4
            || !matches!(fields[0], "100644" | "100755")
            || fields[1] != "blob"
            || !hex(fields[2], 40)
            || !valid_path(path)
        {
            return Err(format!("Unsupported file in pinned skill source: {path}").into());
        }
        let size: usize = fields[3].parse()?;
        if !(1..=MAX_FILE).contains(&size)
            || total + size > MAX_BYTES
            || files.len() >= 256
        {
            return Err("Pinned skill source exceeds package limits.".into());
        }
        let bytes = git(directory, &["cat-file", "blob", fields[2]], size).await?;
        if bytes.len() != size || bytes.contains(&0) {
            return Err("Unexpected or binary skill content.".into());
        }
        files.insert(path.to_owned(), String::from_utf8(bytes)?);
        total += size;
        seen.extend(roots);
    }
    if seen.len() != pin.include.len()
        || !files.contains_key(&pin.entrypoint)
        || pin.paths.iter().any(|p| !files.contains_key(p))
    {
        return Err("Pinned skill selection is incomplete.".into());
    }
    Ok(files)
}

pub(super) fn synchronize(
    mut text: String,
    mut manifest: Value,
    mut packages: Vec<Package>,
) -> Result<()> {
    validate(&packages)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    for (id, pin) in pins(&manifest)? {
        let files = runtime.block_on(fetch(&pin))?;
        let digest = source::content_hash(&files)?;
        let entry = packages
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or("Missing configured skill.")?;
        entry.files = files;
        entry.version = pin.version;
        entry.entrypoint = pin.entrypoint;
        entry.sources = vec![format!(
            "https://github.com/{}/tree/{}",
            pin.update.repository, pin.revision
        )];
        entry.revision = Some(pin.revision);
        if pin.content_hash != digest {
            // Preserve ordering and formatting throughout the shared npm manifest.
            let old = format!("\"{}\"", pin.content_hash);
            if text.matches(&old).count() != 1 {
                return Err(
                    "Cannot uniquely locate the skill hash in package.json.".into()
                );
            }
            text = text.replacen(&old, &format!("\"{digest}\""), 1);
            manifest["config"]["skills"][&id]["contentHash"] = digest.into();
        }
        println!(
            "{}: {} verified files at {}",
            id,
            entry.files.len(),
            entry.revision.as_deref().unwrap_or_default()
        );
    }
    if serde_json::from_str::<Value>(&text)? != manifest {
        return Err("Unexpected manifest edit.".into());
    }
    verify(&manifest, &packages)?;
    let mut bytes = Vec::new();
    let mut json = serde_json::Serializer::with_formatter(
        &mut bytes,
        serde_json::ser::PrettyFormatter::with_indent(b"    "),
    );
    packages.serialize(&mut json)?;
    bytes.push(b'\n');
    let original = fs::read(BUNDLE)?;
    // Ignore cosmetic differences produced by JSON printers when nothing in the bundle changed.
    if serde_json::from_slice::<Vec<Package>>(&original)? != packages {
        replace(Path::new(BUNDLE), &bytes)?;
    }
    if fs::read("package.json")? != text.as_bytes() {
        replace(Path::new("package.json"), text.as_bytes())?;
    }
    Ok(())
}

fn replace(file: &Path, bytes: &[u8]) -> Result<()> {
    let mut temporary = Builder::new().suffix(".json").tempfile_in(
        file.parent()
            .filter(|s| !s.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?;
    temporary
        .as_file()
        .set_permissions(fs::metadata(file)?.permissions())?;
    temporary.write_all(bytes)?;
    let temporary = temporary.into_temp_path();
    if file == Path::new(BUNDLE) {
        crate::command(crate::bun().args(["fmt", "--no-script"]).arg(&temporary))?;
    }
    temporary.persist(file)?;
    Ok(())
}
