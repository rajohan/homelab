use crate::{installation, view};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;
use std::{
    collections::HashSet,
    error::Error,
    fs::{self, File},
    io,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};
use uuid::Uuid;
use webview2_com::{CoreWebView2EnvironmentOptions, Microsoft::Web::WebView2::Win32::*};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_DELETE_ON_CLOSE, FILE_FLAG_OPEN_REPARSE_POINT,
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub fn website(input: &str) -> bool {
    if input.encode_utf16().count() > 2048
        || input
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return false;
    }
    let Ok(url) = url::Url::parse(input) else {
        return false;
    };
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || matches!(url.port(), Some(53 | 2375 | 2376))
    {
        return false;
    }
    match url.host() {
        Some(url::Host::Domain(h)) => {
            let h = h.trim_end_matches('.');
            !matches!(h, "localhost" | "loopback" | "metadata.google.internal")
                && !h.ends_with(".localhost")
        }
        Some(url::Host::Ipv4(ip)) => {
            ip.octets()[0] != 0 && !ip.is_loopback() && !ip.is_link_local()
        }
        Some(url::Host::Ipv6(ip)) => {
            !ip.is_unspecified()
                && !ip.is_loopback()
                && !ip.is_unicast_link_local()
                && ip.to_ipv4_mapped().is_none()
        }
        None => false,
    }
}
pub fn resource(input: &str) -> bool {
    if website(input) || matches!(input, "about:blank" | "about:srcdoc") {
        return true;
    }
    let Some((scheme, rest)) = input.split_once(':') else {
        return false;
    };
    if scheme.eq_ignore_ascii_case("ws") {
        return website(&format!("http:{rest}"));
    }
    if scheme.eq_ignore_ascii_case("wss") {
        return website(&format!("https:{rest}"));
    }
    scheme.eq_ignore_ascii_case("blob") || scheme.eq_ignore_ascii_case("data")
}
pub fn engine() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let dir = exe.parent().ok_or("Invalid installation")?;
    let (engine, pin) = crate::loader::browser_engine(dir)?;
    let version = crate::loader::available_version(&engine)?;
    if version != pin {
        return Err("The signed Homelab browser runtime is unavailable.".into());
    }
    Ok(engine)
}
pub fn environment(path: &Path) -> Result<ICoreWebView2Environment> {
    let engine = engine()?;
    let pac = STANDARD.encode(include_bytes!(
        "../../../../apps/mira/native/windows/browser-network.pac"
    ));
    let settings = CoreWebView2EnvironmentOptions::default();
    unsafe {
        settings.set_allow_single_sign_on_using_os_primary_account(false);
        settings.set_are_browser_extensions_enabled(false);
        settings.set_exclusive_user_data_folder_access(true);
        settings.set_additional_browser_arguments(format!("--proxy-pac-url=data:application/x-ns-proxy-autoconfig;base64,{pac} --disable-quic --force-webrtc-ip-handling-policy=disable_non_proxied_udp --auth-server-allowlist=blocked.invalid --auth-negotiate-delegate-allowlist=blocked.invalid --auth-schemes=basic,digest --disable-background-networking"));
    }
    let options: ICoreWebView2EnvironmentOptions = settings.into();
    view::Surface::environment(Some(&engine), path, Some(&options))
}
fn directory(path: &Path) -> Result<()> {
    installation::local_path(path, true)?;
    fs::create_dir_all(path)?;
    installation::local_path(path, true)?;
    Ok(())
}
pub(super) fn lock(parent: &Path, id: Uuid, ephemeral: bool) -> Result<File> {
    directory(parent)?;
    let p = parent.join(format!("{id}.lock"));
    installation::local_path(&p, true)?;
    Ok(File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .custom_flags(
            FILE_FLAG_OPEN_REPARSE_POINT.0
                | if ephemeral {
                    FILE_FLAG_DELETE_ON_CLOSE.0
                } else {
                    0
                },
        )
        .open(&p)?)
}
fn root() -> Result<PathBuf> {
    Ok(installation::data_directory()?.join("BrowserProfiles"))
}
pub fn guid(value: &Value) -> Result<Uuid> {
    let s = value.as_str().ok_or("Invalid identifier")?;
    let id = Uuid::parse_str(s)?;
    if !id.to_string().eq_ignore_ascii_case(s) {
        return Err("Invalid identifier".into());
    }
    Ok(id)
}
pub struct Profile {
    pub path: PathBuf,
    temporary: bool,
    _lock: Option<File>,
}
impl Profile {
    pub fn open(data: &Value) -> Result<Self> {
        let root = root()?;
        let (path, hold) = match data.get("savedProfileId") {
            Some(id) => {
                let id = guid(id)?;
                let parent = root.join("saved").join(guid(&data["ownerId"])?.to_string());
                let lease = lock(&parent, id, false)?;
                (parent.join(id.to_string()), Some(lease))
            }
            None => (
                root.join("temporary").join(Uuid::new_v4().to_string()),
                None,
            ),
        };
        directory(&path)?;
        Ok(Self {
            path,
            temporary: hold.is_none(),
            _lock: hold,
        })
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        if self.temporary {
            let deadline = std::time::Instant::now() + Duration::from_secs(8);
            loop {
                if installation::local_path(&self.path, true).is_err() {
                    return;
                }
                match fs::remove_dir_all(&self.path) {
                    Ok(()) => return,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => return,
                    Err(_) if std::time::Instant::now() < deadline => {
                        // Controller.Close schedules teardown on this STA, including the profile lock.
                        super::pump();
                        thread::sleep(Duration::from_millis(40));
                    }
                    Err(_) => return,
                }
            }
        }
    }
}
pub fn prune(data: &Value) -> Result<()> {
    let owner = guid(&data["ownerId"])?;
    let keep = data["profileIds"]
        .as_array()
        .filter(|a| a.len() <= 4)
        .ok_or("Invalid retained profiles")?
        .iter()
        .map(guid)
        .collect::<Result<HashSet<_>>>()?;
    let dir = root()?.join("saved").join(owner.to_string());
    installation::local_path(&dir, true)?;
    if !dir.try_exists()? {
        return Ok(());
    }
    for item in fs::read_dir(&dir)? {
        let item = item?;
        let path = item.path();
        let Ok(id) = guid(&Value::from(item.file_name().to_string_lossy().as_ref()))
        else {
            continue;
        };
        if keep.contains(&id)
            || !item.file_type()?.is_dir()
            || installation::local_path(&path, true).is_err()
        {
            continue;
        }
        if let Ok(_lock) = lock(&dir, id, false) {
            fs::remove_dir_all(path)?;
        }
    }
    Ok(())
}
