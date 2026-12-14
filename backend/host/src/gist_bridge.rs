//! Copies the reviewed portable settings and extension versions from the owner's Windows
//! settings Gist into code-server on Main. Windows is the source; nothing is written to
//! GitHub, and no extension is ever removed.
//!
//! No setting value or source text is printed: a failure is one fixed line.
use crate::{Result, command, digest, local, python_json::Node};
use reqwest_mcp::{Client, Url, header, redirect::Policy};
use serde_json::{Map, Value, json};
use std::{
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const GIST: &str = "e85723cb69a0ba6def63e56e76668c43";
const OWNER: &str = "rajohan";
const ROOT: &str = "/srv/appdata/code-server/.local/share/code-server";
const SETTINGS: &str =
    "/srv/appdata/code-server/.local/share/code-server/User/settings.json";
const EXTENSIONS: &str = "/srv/appdata/code-server/.local/share/code-server/extensions";
const STATE: &str = "/srv/appdata/code-server/.local/state/gist-settings-bridge";
const CONFIG: &str = "/etc/code-server/gist-bridge.json";
const FILES: [&str; 2] = ["settings.json", "extensions.json"];
const LIMIT: usize = 1_000_000;
/// Extensions the registry does not carry. They are reported, never installed from here.
const STATIC: [&str; 2] = [
    "fabiospampinato.vscode-monokai-night",
    "mrmlnc.vscode-json5",
];
const ALLOWED_SETTINGS: [&str; 28] = [
    "workbench.iconTheme",
    "workbench.colorTheme",
    "editor.fontLigatures",
    "editor.fontFamily",
    "editor.fontSize",
    "editor.lineHeight",
    "editor.rulers",
    "editor.defaultFormatter",
    "editor.formatOnSave",
    "editor.codeActionsOnSave",
    "oxc.fixKind",
    "oxc.lint.run",
    "oxc.typeAware",
    "oxc.unusedDisableDirectives",
    "editor.detectIndentation",
    "editor.insertSpaces",
    "editor.tabSize",
    "files.eol",
    "material-icon-theme.activeIconPack",
    "cSpell.userWords",
    "reactSnippets.settings.importReactOnTop",
    "explorer.fileNesting.patterns",
    "tailwindCSS.classAttributes",
    "tailwindCSS.classFunctions",
    "chat.viewSessions.orientation",
    "terminal.integrated.initialHint",
    "files.associations",
    "cSpell.language",
];
const ALLOWED_EXTENSIONS: [&str; 17] = [
    "bradlc.vscode-tailwindcss",
    "christian-kohler.npm-intellisense",
    "codeandstuff.package-json-upgrade",
    "dsznajder.es7-react-js-snippets",
    "editorconfig.editorconfig",
    "fabiospampinato.vscode-monokai-night",
    "formulahendry.auto-rename-tag",
    "mrmlnc.vscode-json5",
    "ms-vscode.hexeditor",
    "naumovs.color-highlight",
    "oderwat.indent-rainbow",
    "oxc.oxc-vscode",
    "pkief.material-icon-theme",
    "qwtel.sqlite-viewer",
    "streetsidesoftware.code-spell-checker",
    "wix.vscode-import-cost",
    "xabikos.javascriptsnippets",
];

fn ensure(ok: bool, reason: &'static str) -> Result<()> {
    if ok { Ok(()) } else { Err(reason.into()) }
}

/// JSON with comments and trailing commas, as VS Code writes its settings.
fn jsonc<T: serde::de::DeserializeOwned>(text: &str) -> Result<T> {
    let source: Vec<char> = text.chars().collect();
    let mut clean = String::with_capacity(text.len());
    let (mut string, mut escaped) = (false, false);
    let mut i = 0;
    while i < source.len() {
        let c = source[i];
        if string {
            clean.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                string = false;
            }
        } else if c == '"' {
            string = true;
            clean.push(c);
        } else if c == '/' && source.get(i + 1) == Some(&'/') {
            while i < source.len() && source[i] != '\n' {
                i += 1;
            }
            clean.push('\n');
        } else if c == '/' && source.get(i + 1) == Some(&'*') {
            let end = (i + 2..source.len().saturating_sub(1))
                .find(|at| source[*at] == '*' && source[at + 1] == '/')
                .ok_or("Unterminated JSONC comment")?;
            clean.push(' ');
            i = end + 1;
        } else {
            clean.push(c);
        }
        i += 1;
    }
    ensure(!string, "Unterminated JSONC string")?;
    // The comments are gone, so a comma before a closing bracket is a trailing one.
    let source: Vec<char> = clean.chars().collect();
    let mut result = String::with_capacity(clean.len());
    (string, escaped) = (false, false);
    for (i, c) in source.iter().copied().enumerate() {
        if string {
            result.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                string = false;
            }
            continue;
        }
        if c == '"' {
            string = true;
        } else if c == ','
            && matches!(
                source[i + 1..].iter().find(|c| !c.is_whitespace()),
                Some(']' | '}')
            )
        {
            continue;
        }
        result.push(c);
    }
    Ok(serde_json::from_str(result.trim_start_matches('\u{feff}'))?)
}

fn raw_url(name: &str) -> String {
    format!("https://gist.githubusercontent.com/{OWNER}/{GIST}/raw/{name}")
}

/// Whether the address is the named file of the approved Gist, at its head or at one
/// revision, which is where GitHub redirects the head to.
fn approved_raw(url: &Url, name: &str) -> bool {
    let prefix = format!("/{OWNER}/{GIST}/raw/");
    let Some(rest) = url.path().strip_prefix(&prefix) else {
        return false;
    };
    let file = match rest.split_once('/') {
        Some((revision, file)) => {
            if revision.len() != 40
                || !revision
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return false;
            }
            file
        }
        None => rest,
    };
    url.scheme() == "https"
        && url.host_str() == Some("gist.githubusercontent.com")
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && file == name
}

async fn text(
    client: &Client,
    url: &str,
    allowed: impl Fn(&Url) -> bool,
) -> Result<String> {
    let mut url = Url::parse(url)?;
    for _ in 0..4 {
        ensure(allowed(&url), "Unexpected download location")?;
        let mut response = client
            .get(url.clone())
            .header(header::CACHE_CONTROL, "no-cache")
            .send()
            .await
            .map_err(|_| "Approved source unavailable")?;
        if matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
            let location = response
                .headers()
                .get(header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .ok_or("Approved source unavailable")?;
            url = url.join(location)?;
            continue;
        }
        ensure(
            response.status().as_u16() == 200,
            "Approved source unavailable",
        )?;
        ensure(
            response.content_length().unwrap_or(0) <= LIMIT as u64,
            "Source exceeds limit",
        )?;
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "Approved source unavailable")?
        {
            ensure(body.len() + chunk.len() <= LIMIT, "Source exceeds limit")?;
            body.extend_from_slice(&chunk);
        }
        return Ok(String::from_utf8(body)?);
    }
    Err("Too many redirects".into())
}

struct Snapshot {
    settings: Node,
    extensions: Value,
    digests: Map<String, Value>,
}

/// Both files, read twice: a Gist that changes between the two samples waits for the
/// next run, so settings and extensions always come from the same revision.
async fn source(client: &Client) -> Result<Snapshot> {
    let mut samples = Vec::new();
    for _ in 0..2 {
        let mut sample = Vec::new();
        for name in FILES {
            let body =
                text(client, &raw_url(name), |url| approved_raw(url, name)).await?;
            sample.push(body);
        }
        samples.push(sample);
    }
    ensure(
        samples[0] == samples[1],
        "Source changed during sample; defer to next run",
    )?;
    let first = &samples[0];
    Ok(Snapshot {
        settings: jsonc(&first[0])?,
        extensions: jsonc(&first[1])?,
        digests: FILES
            .iter()
            .zip(first)
            .map(|(name, body)| {
                (
                    (*name).to_owned(),
                    digest::bytes_hash(body.as_bytes()).into(),
                )
            })
            .collect(),
    })
}

/// A value as `JSON.stringify` writes it, on one line or indented by two spaces. Object
/// keys keep their order, which is how the owner arranged the settings file.
fn render(node: &Node, depth: Option<usize>, out: &mut String) -> Result<()> {
    let line = |out: &mut String, depth: Option<usize>| {
        if let Some(depth) = depth {
            out.push('\n');
            out.push_str(&"  ".repeat(depth));
        }
    };
    let inner = depth.map(|depth| depth + 1);
    match node {
        Node::Null => out.push_str("null"),
        Node::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
        Node::Number(value) => match value.as_f64() {
            // JavaScript has one number type and writes a whole number without a fraction.
            Some(float)
                if value.is_f64() && float.fract() == 0.0 && float.abs() < 1e15 =>
            {
                out.push_str(&format!("{float:.0}"));
            }
            _ => out.push_str(&value.to_string()),
        },
        Node::Text(value) => out.push_str(&serde_json::to_string(value)?),
        Node::List(items) if items.is_empty() => out.push_str("[]"),
        Node::Map(items) if items.is_empty() => out.push_str("{}"),
        Node::List(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                line(out, inner);
                render(item, inner, out)?;
            }
            line(out, depth);
            out.push(']');
        }
        Node::Map(items) => {
            out.push('{');
            for (index, (key, item)) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                line(out, inner);
                out.push_str(&serde_json::to_string(key)?);
                out.push(':');
                if depth.is_some() {
                    out.push(' ');
                }
                render(item, inner, out)?;
            }
            line(out, depth);
            out.push('}');
        }
    }
    Ok(())
}

type Settings = Vec<(String, Node)>;

/// The reviewed keys of the source, and how many other keys it has.
fn portable(input: &Node) -> Result<(Settings, usize)> {
    let input = input.entries().ok_or("Settings must be an object")?;
    let private = regex::Regex::new(
        r"[A-Za-z]:[\\/]|https?://[^/@\s]+:[^/@\s]+@|-----BEGIN .*PRIVATE KEY-----|gh[pousr]_[A-Za-z0-9]{20,}",
    )?;
    let mut selected = Settings::new();
    let mut ignored = 0;
    for (key, value) in input {
        if !ALLOWED_SETTINGS.contains(&key.as_str()) {
            ignored += 1;
            continue;
        }
        let mut text = String::new();
        render(value, None, &mut text)?;
        ensure(
            text.len() <= 65_536 && !private.is_match(&text),
            "Portable value requires private review",
        )?;
        if key == "editor.defaultFormatter" {
            ensure(
                *value == Node::Null
                    || value
                        .text()
                        .is_some_and(|id| ALLOWED_EXTENSIONS.contains(&id)),
                "Unreviewed default formatter",
            )?;
        }
        selected.push((key.clone(), value.clone()));
    }
    ensure(!selected.is_empty(), "Empty portable source rejected")?;
    Ok((selected, ignored))
}

fn version(text: &str) -> bool {
    let (numbers, suffix) = match text.split_once('-') {
        Some((numbers, suffix)) => (numbers, Some(suffix)),
        None => (text, None),
    };
    let parts: Vec<&str> = numbers.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
        && suffix.is_none_or(|suffix| {
            !suffix.is_empty()
                && suffix
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        })
}

struct Pending {
    id: String,
    version: String,
    manual: bool,
}

/// The reviewed extensions whose installed version differs from the source, and how many
/// other extensions the source lists.
fn extension_plan(
    input: &Value,
    installed: &Map<String, Value>,
) -> Result<(Vec<Pending>, usize)> {
    let input = input
        .as_array()
        .filter(|list| list.len() <= 300)
        .ok_or("Invalid extension list")?;
    let mut wanted = Vec::new();
    let mut pending = Vec::new();
    let mut ignored = 0;
    for item in input {
        let (Some(id), Some(wants)) = (
            item.get("id").and_then(Value::as_str),
            item.get("version").and_then(Value::as_str),
        ) else {
            return Err("Invalid extension record".into());
        };
        let id = id.to_lowercase();
        if !ALLOWED_EXTENSIONS.contains(&id.as_str()) {
            ignored += 1;
            continue;
        }
        ensure(
            !wanted.contains(&id) && version(wants),
            "Duplicate or invalid extension version",
        )?;
        if installed.get(&id).and_then(Value::as_str) != Some(wants) {
            pending.push(Pending {
                manual: STATIC.contains(&id.as_str()),
                version: wants.to_owned(),
                id: id.clone(),
            });
        }
        wanted.push(id);
    }
    Ok((pending, ignored))
}

/// Resume after the last attempted ID, even if it succeeded and left the queue.
/// The allowlist gives a stable order independent of the Windows export order.
fn extension_batch<'a>(
    pending: &'a [Pending],
    last: Option<&str>,
) -> impl Iterator<Item = &'a Pending> {
    let offset = last
        .and_then(|id| ALLOWED_EXTENSIONS.iter().position(|&name| name == id))
        .map_or(0, |index| index + 1);
    ALLOWED_EXTENSIONS[offset..]
        .iter()
        .chain(&ALLOWED_EXTENSIONS[..offset])
        .filter_map(|&id| pending.iter().find(|item| !item.manual && item.id == id))
        .take(2)
}

struct Merged {
    result: Settings,
    changed: usize,
    removed: usize,
}

/// The local settings with the source's reviewed keys laid over them. A key this bridge
/// set earlier and the source no longer has is removed; every other local key stays, and
/// every key keeps its place.
fn merge(current: &Node, upstream: &Settings, previous: &[String]) -> Result<Merged> {
    let current = current.entries().ok_or("Invalid current state")?;
    ensure(
        previous
            .iter()
            .all(|key| ALLOWED_SETTINGS.contains(&key.as_str())),
        "Invalid current state",
    )?;
    let mut result = current.to_vec();
    let before = result.len();
    result.retain(|(key, _)| {
        !previous.contains(key) || upstream.iter().any(|(name, _)| name == key)
    });
    let removed = before - result.len();
    let mut changed = 0;
    for (key, value) in upstream {
        match result.iter_mut().find(|(name, _)| name == key) {
            Some(entry) if entry.1 == *value => (),
            Some(entry) => {
                entry.1 = value.clone();
                changed += 1;
            }
            None => {
                result.push((key.clone(), value.clone()));
                changed += 1;
            }
        }
    }
    Ok(Merged {
        result,
        changed,
        removed,
    })
}

/// The metadata of a file or directory that no symbolic link leads to and `owner` owns.
fn safe(path: &str, directory: bool, owner: u32) -> Result<fs::Metadata> {
    let mut cursor = std::path::PathBuf::from("/");
    for component in path.trim_start_matches('/').split('/') {
        cursor.push(component);
        ensure(
            !fs::symlink_metadata(&cursor)?.file_type().is_symlink(),
            "Symbolic path refused",
        )?;
    }
    let found = fs::symlink_metadata(path)?;
    ensure(
        if directory {
            found.is_dir()
        } else {
            found.is_file()
        },
        "Unexpected file type",
    )?;
    ensure(found.uid() == owner, "Unexpected owner")?;
    Ok(found)
}

struct Local {
    found: fs::Metadata,
    bytes: Vec<u8>,
    value: Node,
}

fn read_settings(owner: u32) -> Result<Local> {
    let found = safe(SETTINGS, false, owner)?;
    ensure(found.len() <= LIMIT as u64, "Local settings too large")?;
    let bytes = fs::read(SETTINGS)?;
    let value = jsonc(std::str::from_utf8(&bytes)?)?;
    Ok(Local {
        found,
        bytes,
        value,
    })
}

/// Write beside the target and rename over it, then make the rename durable.
fn atomic(path: &str, bytes: &[u8], mode: u32, owner: u32) -> Result<()> {
    let parent = Path::new(path).parent().ok_or("Unexpected file type")?;
    safe(parent.to_str().ok_or("Unexpected file type")?, true, owner)?;
    let mut staged = tempfile::Builder::new()
        .prefix(".gist-bridge-")
        .tempfile_in(parent)?;
    staged
        .as_file()
        .set_permissions(fs::Permissions::from_mode(mode))?;
    staged.write_all(bytes)?;
    staged.as_file().sync_all()?;
    staged.persist(path).map_err(|e| e.error)?;
    fs::File::open(parent)?.sync_all()?;
    Ok(())
}

fn pretty(value: &impl serde::Serialize) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// The installed version of each reviewed extension, from code-server's own index.
fn inventory(owner: u32) -> Result<Map<String, Value>> {
    safe(EXTENSIONS, true, owner)?;
    let file = format!("{EXTENSIONS}/extensions.json");
    ensure(
        safe(&file, false, owner)?.len() <= LIMIT as u64,
        "Extension index too large",
    )?;
    let entries: Value = serde_json::from_slice(&fs::read(&file)?)?;
    let entries = entries
        .as_array()
        .filter(|list| list.len() <= 300)
        .ok_or("Invalid active extension index")?;
    let mut found = Map::new();
    for entry in entries {
        let (Some(id), Some(version)) = (
            entry.pointer("/identifier/id").and_then(Value::as_str),
            entry.get("version").and_then(Value::as_str),
        ) else {
            return Err("Invalid installed extension metadata".into());
        };
        let id = id.to_lowercase();
        if ALLOWED_EXTENSIONS.contains(&id.as_str()) {
            ensure(
                found.insert(id, version.into()).is_none(),
                "Duplicate active extension",
            )?;
        }
    }
    Ok(found)
}

/// Whether the registry has exactly this version for Linux, with nothing in it that pulls
/// in an extension outside the reviewed list.
async fn registry_check(client: &Client, item: &Pending) -> Result<()> {
    ensure(
        ALLOWED_EXTENSIONS.contains(&item.id.as_str())
            && !item.manual
            && version(&item.version),
        "Unapproved automatic extension",
    )?;
    let (namespace, name) = item
        .id
        .split_once('.')
        .ok_or("Unapproved automatic extension")?;
    let address = format!(
        "https://open-vsx.org/api/{namespace}/{name}/{}",
        item.version
    );
    let body = text(client, &address, |url| url.as_str() == address).await?;
    let record: Value = serde_json::from_str(&body)?;
    let lower = |field: &str| {
        record
            .get(field)
            .and_then(Value::as_str)
            .map(str::to_lowercase)
    };
    let absent = |field: &str| {
        record.get(field).is_none_or(|value| {
            value.is_null() || value == false || value.as_str() == Some("")
        })
    };
    ensure(
        lower("namespace").as_deref() == Some(namespace)
            && lower("name").as_deref() == Some(name)
            && record.get("version").and_then(Value::as_str)
                == Some(item.version.as_str())
            && absent("error"),
        "Registry identity mismatch",
    )?;
    ensure(
        absent("targetPlatform")
            || matches!(
                record["targetPlatform"].as_str(),
                Some("universal" | "linux-x64")
            ),
        "Non-Linux extension refused",
    )?;
    let reviewed = |field: &str| match record.get(field) {
        None | Some(Value::Null) => true,
        Some(Value::Array(list)) => list.iter().all(|id| {
            id.as_str().is_some_and(|id| {
                ALLOWED_EXTENSIONS.contains(&id.to_lowercase().as_str())
            })
        }),
        Some(_) => false,
    };
    ensure(
        reviewed("extensionDependencies") && reviewed("extensionPack"),
        "New transitive extension requires review",
    )
}

async fn install(item: &Pending, owner: u32) -> Result<()> {
    let wanted = format!("{}@{}", item.id, item.version);
    let args = [
        "--config",
        "/etc/code-server/config.yaml",
        "--user-data-dir",
        ROOT,
        "--extensions-dir",
        EXTENSIONS,
        "--install-extension",
        &wanted,
        "--force",
    ];
    let mut code_server = command::prepared("/usr/bin/code-server", args, false, None)?;
    code_server
        .env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .env("HOME", "/srv/appdata/code-server")
        .env("LANG", "C.UTF-8");
    let (status, _, _) =
        command::capture_command(code_server, None, Duration::from_secs(120)).await?;
    ensure(
        status.success()
            && inventory(owner)?.get(&item.id).and_then(Value::as_str)
                == Some(item.version.as_str()),
        "Native extension operation failed; output suppressed",
    )
}

/// `homelab-host code-server-gist-bridge check | initialize --expected-sha256 HASH |
/// apply`, as the `code-server` account on Main.
pub(crate) async fn run(args: &[String]) {
    if let Err(error) = bridge(args).await {
        // Only the fixed reasons of this module are named; anything else stays private.
        let reason = error.to_string();
        let known = reason.is_ascii()
            && reason
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b" ,;-".contains(&b));
        eprintln!(
            "Portable Gist bridge stopped safely{}. Source and settings values are not shown.",
            if known {
                format!(": {reason}")
            } else {
                String::new()
            }
        );
        std::process::exit(1);
    }
}

async fn bridge(args: &[String]) -> Result<()> {
    let mode = args.first().map(String::as_str).unwrap_or_default();
    ensure(
        matches!(mode, "check" | "initialize" | "apply"),
        "Use check, initialize --expected-sha256 HASH, or apply",
    )?;
    // The entry is read before anything else can replace the static buffer.
    let entry = unsafe { libc::getpwnam(c"code-server".as_ptr()) };
    ensure(!entry.is_null(), "Wrong service account")?;
    let owner = unsafe { (*entry).pw_uid };
    ensure(
        !local::root()
            && crate::short_hostname()? == "main"
            && unsafe { libc::geteuid() } == owner,
        "Run only as unprivileged code-server on Main",
    )?;
    ensure(
        safe(CONFIG, false, 0)?.mode() & 0o022 == 0,
        "Config is writable outside root",
    )?;
    let policy: Value = serde_json::from_slice(&fs::read(CONFIG)?)?;
    ensure(
        policy["version"] == 1
            && policy["gist"] == GIST
            && policy["owner"] == OWNER
            && policy["updateReviewedExtensions"].is_boolean()
            && policy.as_object().is_some_and(|fields| fields.len() == 4),
        "Unexpected bridge policy",
    )?;
    ensure(
        safe(STATE, true, owner)?.mode() & 0o077 == 0,
        "State directory must be private",
    )?;
    // One run at a time; the timer's next run takes over. The first run creates the lock
    // in the private state directory, which `initialize` meets before anything else has.
    let lock = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(format!("{STATE}/run.lock"))?;
    ensure(lock.try_lock().is_ok(), "Another run is in progress")?;

    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let client = Client::builder()
        .no_proxy()
        .https_only(true)
        .redirect(Policy::none())
        .timeout(Duration::from_secs(15))
        .user_agent("homelab-portable-gist-reader")
        .build()?;
    let snapshot = source(&client).await?;
    let (selected, ignored_settings) = portable(&snapshot.settings)?;
    let before = read_settings(owner)?;
    let state_file = format!("{STATE}/state.json");
    let managed: Vec<&String> = selected.iter().map(|(key, _)| key).collect();
    if mode == "initialize" {
        ensure(
            matches!(args, [_, flag, hash]
                if flag == "--expected-sha256"
                    && crate::software::hex(hash, 64)
                    && digest::bytes_hash(&before.bytes) == *hash),
            "Exact reviewed post-import hash required",
        )?;
        ensure(
            fs::symlink_metadata(&state_file).is_err(),
            "Existing state not adopted",
        )?;
        let state = json!({"version": 1, "gist": GIST, "managedKeys": managed,
            "sourceDigests": snapshot.digests});
        atomic(&state_file, &pretty(&state)?, 0o600, owner)?;
        println!(
            "{}",
            json!({"initialized": true, "managed_keys": managed.len(),
                "settings_unchanged": true})
        );
        return Ok(());
    }
    safe(&state_file, false, owner)?;
    let state: Value = serde_json::from_slice(&fs::read(&state_file)?)?;
    ensure(
        state["version"] == 1 && state["gist"] == GIST,
        "Unknown bridge state",
    )?;
    let previous: Vec<String> = serde_json::from_value(state["managedKeys"].clone())
        .map_err(|_| "Unknown bridge state")?;
    let settings = merge(&before.value, &selected, &previous)?;
    let (pending, ignored_extensions) =
        extension_plan(&snapshot.extensions, &inventory(owner)?)?;
    if mode == "check" {
        println!(
            "{}",
            json!({"mode": "check", "changed_portable_keys": settings.changed,
                "removed_managed_keys": settings.removed,
                "ignored_settings": ignored_settings,
                "pending_extensions": pending.len(),
                "ignored_extensions": ignored_extensions})
        );
        return Ok(());
    }
    // Only reviewed extensions the registry carries are updated, two per run.
    let (mut updated, mut registry_failed, mut install_failed) = (0, 0, 0);
    let mut last = state["lastAttemptedExtension"].as_str();
    if policy["updateReviewedExtensions"] == true {
        for item in extension_batch(&pending, last) {
            last = Some(&item.id);
            if registry_check(&client, item).await.is_err() {
                registry_failed += 1;
            } else if install(item, owner).await.is_err() {
                install_failed += 1;
            } else {
                updated += 1;
            }
        }
    }
    let after = read_settings(owner)?;
    ensure(
        after.bytes == before.bytes && after.found.ino() == before.found.ino(),
        "Concurrent local settings write; defer",
    )?;
    if settings.changed > 0 || settings.removed > 0 {
        let mut text = String::new();
        render(&Node::Map(settings.result), Some(0), &mut text)?;
        text.push('\n');
        atomic(
            SETTINGS,
            text.as_bytes(),
            before.found.mode() & 0o777,
            owner,
        )?;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let state = json!({"version": 1, "gist": GIST, "managedKeys": managed,
        "sourceDigests": snapshot.digests, "lastSuccess": now,
        "lastAttemptedExtension": last});
    atomic(&state_file, &pretty(&state)?, 0o600, owner)?;
    println!(
        "{}",
        json!({"mode": "apply", "changed_portable_keys": settings.changed,
            "removed_managed_keys": settings.removed, "extensions_updated": updated,
            "extensions_failed_or_unavailable": registry_failed + install_failed,
            "extension_registry_failures": registry_failed,
            "extension_install_failures": install_failed,
            "extensions_pending": pending.len() - updated,
            "static_extensions_pending_review":
                pending.iter().filter(|item| item.manual).count(),
            "github_writes": 0})
    );
    Ok(())
}
