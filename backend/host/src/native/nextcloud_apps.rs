//! Nextcloud's apps from its app store. Nextcloud knows which release of an app suits
//! this installation, and it checks an app's signature when it installs one. Its console
//! cannot run as the web server's account inside the software inventory's sandbox, so
//! `homelab-nextcloud-apps.service` asks it every hour and leaves the answer where the
//! inventory reads it.
use super::*;
use chrono::Utc;
use serde::Serialize;
use std::{collections::BTreeMap, io::Read};

/// The items of the apps: this, then the app's ID.
pub(crate) const PREFIX: &str = "application:nextcloud-app:";
const STATE: &str = "/var/lib/homelab-nextcloud-apps/apps.json";
const UNIT: &str = "homelab-nextcloud-apps.service";
/// How old an answer the inventory still reports: three missed hourly checks.
const FRESH: i64 = 3 * 60 * 60;

/// An enabled app that Nextcloud does not ship.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct App {
    pub id: String,
    pub name: String,
    pub installed: String,
    /// The newer release the app store offers this installation, if any.
    pub available: Option<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct State {
    checked_at: i64,
    apps: Vec<App>,
}

fn id(s: &str) -> bool {
    s.len() <= 64
        && s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}
/// A release as numbers. The app store offers stable releases unless asked otherwise.
fn numbers(s: &str) -> Option<Vec<u64>> {
    let parts = s
        .split('.')
        .map(|p| {
            (!p.is_empty() && p.len() <= 9 && p.bytes().all(|b| b.is_ascii_digit()))
                .then(|| p.parse().ok())
                .flatten()
        })
        .collect::<Option<Vec<u64>>>()?;
    (2..=4).contains(&parts.len()).then_some(parts)
}
fn version(s: &str) -> bool {
    numbers(s).is_some()
}
/// Whether `new` may replace `old`: a later release, and in automatic mode one of the
/// same major version.
pub(super) fn reviewed(old: &str, new: &str, automatic: bool) -> bool {
    match (numbers(old), numbers(new)) {
        (Some(a), Some(b)) => b > a && (!automatic || a[0] == b[0]),
        _ => false,
    }
}

/// The Nextcloud console, as `user` when one is given.
fn console(r: &Value, user: Option<&str>) -> Result<Vec<String>> {
    let mut occ = match user {
        Some(user) => ["/usr/sbin/runuser", "-u", user, "--"]
            .map(String::from)
            .to_vec(),
        None => Vec::new(),
    };
    occ.push(text(r, "php")?.into());
    occ.push(
        Path::new(text(r, "directory")?)
            .join("occ")
            .to_str()
            .ok_or("invalid_native_directory")?
            .into(),
    );
    Ok(occ)
}
/// What the console writes to standard output. It reports some refusals there with a
/// successful exit, so every answer is parsed before it is used.
async fn run(occ: &[String], args: &[&str], seconds: u64) -> Result<String> {
    let (program, base) = occ.split_first().ok_or("invalid_installer_recipe")?;
    let (status, out) = crate::command::capture_with_timeout(
        program,
        base.iter().map(String::as_str).chain(args.iter().copied()),
        false,
        Duration::from_secs(seconds),
    )
    .await?;
    if !status.success() {
        return Err("native_update_command_failed".into());
    }
    Ok(out)
}
/// The enabled apps Nextcloud does not ship, with their versions.
async fn enabled(occ: &[String]) -> Result<BTreeMap<String, String>> {
    let list: Value = serde_json::from_str(
        &run(occ, &["app:list", "--shipped=false", "--output=json"], 120).await?,
    )
    .map_err(|_| "invalid_nextcloud_apps")?;
    // PHP encodes an empty map as an empty array.
    if list["enabled"].as_array().is_some_and(Vec::is_empty) {
        return Ok(BTreeMap::new());
    }
    let apps = list["enabled"]
        .as_object()
        .filter(|apps| apps.len() <= 100)
        .ok_or("invalid_nextcloud_apps")?;
    apps.iter()
        .map(|(app, v)| match v.as_str() {
            Some(v) if id(app) && version(v) => Ok((app.clone(), v.to_owned())),
            _ => Err("invalid_nextcloud_apps".into()),
        })
        .collect()
}
/// The later releases the app store offers, by app: for every app, or for one.
async fn offered(occ: &[String], app: Option<&str>) -> Result<BTreeMap<String, String>> {
    let mut args = vec!["app:update", "--showonly"];
    args.extend(app);
    let mut found = BTreeMap::new();
    for line in run(occ, &args, 300).await?.lines() {
        let Some((app, v)) = line.split_once(" new version available: ") else {
            continue;
        };
        if !id(app) || !version(v) || found.insert(app.to_owned(), v.to_owned()).is_some()
        {
            return Err("invalid_nextcloud_apps".into());
        }
    }
    Ok(found)
}
/// The name an app gives itself in its `appinfo/info.xml`, or its ID.
async fn name(occ: &[String], app: &str) -> Result<String> {
    let path = run(occ, &["app:getpath", app], 60).await?;
    let mut info = String::new();
    File::open(Path::new(path.trim()).join("appinfo/info.xml"))?
        .take(1 << 20)
        .read_to_string(&mut info)?;
    let name = info
        .split_once("<name>")
        .and_then(|(_, rest)| rest.split_once("</name>"))
        .map(|(name, _)| name.trim())
        .filter(|n| {
            !n.is_empty() && n.chars().count() <= 100 && !n.contains(['<', '>', '&'])
        })
        .unwrap_or(app);
    Ok(name.to_owned())
}

/// `homelab-host nextcloud-apps`: asks Nextcloud for its apps and the releases its app
/// store offers, and leaves the answer for the software inventory. Runs as the web
/// server's account.
pub(crate) async fn check() -> Result<()> {
    let driver: Driver = software::native_program("nextcloud-app")?;
    let occ = console(
        driver.recipe.as_ref().ok_or("invalid_installer_recipe")?,
        None,
    )?;
    let offered = offered(&occ, None).await?;
    let mut apps = Vec::new();
    for (app, installed) in enabled(&occ).await? {
        apps.push(App {
            name: name(&occ, &app).await?,
            available: offered.get(&app).cloned(),
            installed,
            id: app,
        });
    }
    let state = State {
        checked_at: Utc::now().timestamp(),
        apps,
    };
    let path = Path::new(STATE);
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().ok_or("invalid_state")?)?;
    serde_json::to_writer(&mut file, &state)?;
    file.persist(path)?;
    Ok(())
}

/// The apps as the last hourly check found them.
pub(crate) fn observe(path: &Path) -> Result<Vec<App>> {
    if path != Path::new(STATE) {
        return Err("native_recipe_changed".into());
    }
    let mut text = String::new();
    File::open(path)?.take(1 << 20).read_to_string(&mut text)?;
    let state: State = serde_json::from_str(&text)?;
    let now = Utc::now().timestamp();
    let mut seen = BTreeSet::new();
    if !(now - FRESH..=now).contains(&state.checked_at)
        || state.apps.len() > 100
        || state.apps.iter().any(|a| {
            !id(&a.id)
                || !seen.insert(&a.id)
                || !version(&a.installed)
                || a.available
                    .as_deref()
                    .is_some_and(|v| !reviewed(&a.installed, v, false))
                || a.name.is_empty()
                || a.name.chars().count() > 100
        })
    {
        return Err("stale_nextcloud_apps".into());
    }
    Ok(state.apps)
}

/// Updates one app to the release the app store offers, after checking that it is still
/// the one offered.
pub(super) async fn install(
    r: &Value,
    item: &str,
    old: &str,
    new: &str,
) -> Result<Active> {
    let app = item
        .strip_prefix(PREFIX)
        .filter(|app| id(app))
        .ok_or("native_recipe_changed")?;
    let _lock = lock(Path::new(text(r, "directory")?))?;
    let occ = console(r, Some(text(r, "user")?))?;
    if enabled(&occ).await?.get(app).map(String::as_str) != Some(old) {
        return Err("native_version_changed".into());
    }
    if offered(&occ, Some(app)).await?.get(app).map(String::as_str) != Some(new) {
        return Err("nextcloud_app_not_offered".into());
    }
    run(&occ, &["app:update", app], 900).await?;
    if enabled(&occ).await?.get(app).map(String::as_str) != Some(new) {
        return Err("native_activation_failed".into());
    }
    // The next inventory reports the new version.
    let _ = software::run("/usr/bin/systemctl", &["start", UNIT], 600).await;
    Ok(Active::Probe)
}
