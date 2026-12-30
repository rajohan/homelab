//! Only unused signed Proxmox images can qualify. APT rechecks its garbage
//! collection marks and calls our last check while holding the package lock.
use crate::{Result, command};
use regex::Regex;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    sync::LazyLock,
    time::Duration,
};

const BOOT: &str = "/usr/sbin/proxmox-boot-tool";
const APT: &str = "/usr/bin/apt-get";
const TOOL: &str = "/usr/local/libexec/homelab-host";
type Images = BTreeSet<String>;
type Version = [u32; 4];

fn version(s: &str) -> Result<Version> {
    static ABI: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^([0-9]+)\.([0-9]+)\.([0-9]+)-([0-9]+)$").unwrap());
    let c = ABI.captures(s).ok_or("unknown_kernel_version")?;
    Ok([c[1].parse()?, c[2].parse()?, c[3].parse()?, c[4].parse()?])
}

fn package(v: &str) -> String {
    format!("proxmox-kernel-{v}-pve-signed")
}

#[derive(PartialEq)]
struct Image {
    version: String,
    held: bool,
}

async fn installed() -> Result<BTreeMap<Version, Image>> {
    let text = command::run(
        "/usr/bin/dpkg-query",
        [
            "-W",
            r"-f=${db:Status-Abbrev} ${Package} ${Version} ${Architecture}\n",
            "proxmox-kernel-*-pve-signed",
        ],
    )
    .await?;
    let mut images = BTreeMap::new();
    for line in text.lines() {
        let fields = line.split_ascii_whitespace().collect::<Vec<_>>();
        match fields.as_slice() {
            ["rc", ..] => continue,
            [status @ ("ii" | "hi"), name, v, "amd64"] if *name == package(v) => {
                let image = Image {
                    version: v.to_string(),
                    held: *status == "hi",
                };
                if images.insert(version(v)?, image).is_some() {
                    return Err("duplicate_kernel".into());
                }
            }
            _ => return Err("unknown_kernel_package".into()),
        }
    }
    Ok(images)
}

// Filenames in comments or in two unrelated boot entries do not form a boot target.
fn boot_entry(cfg: &str, kernel: &str, initrd: &str) -> bool {
    let mut matched = false;
    for line in cfg.lines() {
        let mut words = line.split_ascii_whitespace();
        match words.next() {
            Some("linux" | "linuxefi") => {
                matched = words
                    .next()
                    .is_some_and(|path| Path::new(path).ends_with(kernel));
            }
            Some("initrd" | "initrdefi") if matched => {
                if words
                    .take_while(|s| !s.starts_with('#'))
                    .any(|p| Path::new(p).ends_with(initrd))
                {
                    return true;
                }
                matched = false;
            }
            Some("menuentry" | "submenu" | "}") => matched = false,
            _ => {}
        }
    }
    false
}

async fn check_boot(keep: [&str; 2]) -> Result<()> {
    command::run("/usr/bin/grub-script-check", ["/boot/grub/grub.cfg"]).await?;
    let cfg = fs::read_to_string("/boot/grub/grub.cfg")?;
    let defaults = cfg
        .lines()
        .map(str::trim)
        .filter(|s| s.starts_with("set default="))
        .collect::<Vec<_>>();
    if !defaults.contains(&"set default=\"0\"")
        || defaults
            .iter()
            .any(|s| !matches!(*s, "set default=\"0\"" | "set default=\"${next_entry}\""))
    {
        return Err("custom_boot_default".into());
    }
    for v in keep {
        let kernel = format!("vmlinuz-{v}-pve");
        let initrd = format!("initrd.img-{v}-pve");
        if !boot_entry(&cfg, &kernel, &initrd) {
            return Err("missing_boot_entry".into());
        }
        for name in [kernel, initrd] {
            let meta = fs::symlink_metadata(Path::new("/boot").join(name))?;
            if !meta.is_file() || meta.len() == 0 {
                return Err("missing_boot_image".into());
            }
        }
    }
    let uuids = Path::new("/etc/kernel/proxmox-boot-uuids");
    if uuids.try_exists()? {
        let status = command::run(BOOT, ["status"]).await?;
        let mut count = 0;
        for id in fs::read_to_string(uuids)?
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.starts_with('#'))
        {
            let expected = format!("{id} is configured with:");
            let line = status
                .lines()
                .find(|s| s.starts_with(&expected))
                .ok_or("incomplete_efi_sync")?;
            for v in keep {
                let abi = format!("{v}-pve");
                if !line.split([' ', ',', '(', ')']).any(|part| part == abi) {
                    return Err("missing_efi_kernel".into());
                }
            }
            count += 1;
        }
        if count == 0 {
            return Err("missing_efi_partitions".into());
        }
    } else if Path::new("/sys/firmware/efi").try_exists()? {
        return Err("unknown_efi_layout".into());
    }
    Ok(())
}

fn running() -> Result<String> {
    Ok(fs::read_to_string("/proc/sys/kernel/osrelease")?
        .trim_end()
        .strip_suffix("-pve")
        .ok_or("unexpected_running_kernel")?
        .to_owned())
}

// Keep all unbooted updates and at least one image below the running version.
async fn candidates() -> Result<Images> {
    let installed = installed().await?;
    let running = running()?;
    let current = version(&running)?;
    if installed.get(&current).map(|i| &i.version) != Some(&running) {
        return Err("missing_running_kernel".into());
    }
    let Some((previous, spare)) = installed.range(..current).next_back() else {
        return Ok(Images::new());
    };
    let env = command::run("/usr/bin/grub-editenv", ["list"]).await?;
    if env
        .lines()
        .any(|l| l.starts_with("saved_entry=") || l.starts_with("next_entry="))
        || Path::new("/etc/kernel/proxmox-boot-pin").try_exists()?
        || Path::new("/etc/kernel/proxmox-boot-pin-next").try_exists()?
    {
        return Ok(Images::new());
    }
    let selected = command::run(BOOT, ["kernel", "list"]).await?;
    let (manual, automatic) = selected
        .strip_prefix("Manually selected kernels:\n")
        .and_then(|s| s.split_once("\nAutomatically selected kernels:\n"))
        .ok_or("unexpected_kernel_list")?;
    let mut protected = BTreeSet::new();
    for list in [manual, automatic] {
        let entries = list.trim();
        if entries != "None." {
            if entries.is_empty() {
                return Err("empty_kernel_list".into());
            }
            for abi in entries.split_ascii_whitespace() {
                let v = abi
                    .strip_suffix("-pve")
                    .ok_or("unexpected_kernel_selection")?;
                protected.insert(version(v)?);
            }
        }
    }
    let mut images = Images::new();
    for (abi, image) in installed.range(..*previous) {
        if !image.held && !protected.contains(abi) {
            images.insert(package(&image.version));
        }
    }
    if !images.is_empty() {
        check_boot([&running, &spare.version]).await?;
    }
    Ok(images)
}

fn removal_args(names: &Images) -> Vec<String> {
    let mut args = vec![
        "--no-download".into(),
        "-o".into(),
        "APT::Get::AutomaticRemove=false".into(),
        "remove".into(),
    ];
    args.extend(
        names
            .iter()
            .map(|name| format!("?and(?garbage,?exact-name({name}))")),
    );
    args
}

pub(super) async fn check(expected: &[String]) -> Result<()> {
    let bytes = crate::input_bytes(4 * 1024 * 1024)?;
    let (config, rows) = std::str::from_utf8(&bytes)?
        .split_once("\n\n")
        .ok_or("apt_hook_protocol")?;
    let mut pending: Images = expected.iter().cloned().collect();
    if config.lines().next() != Some("VERSION 3")
        || pending.is_empty()
        || !pending.is_subset(&candidates().await?)
    {
        return Err("kernel_plan_changed".into());
    }
    for line in rows.lines() {
        let fields = line.split_ascii_whitespace().collect::<Vec<_>>();
        match fields.as_slice() {
            [name, v, "amd64", _, ">", "-", "-", _, "**REMOVE**"]
                if *name == package(v) && pending.remove(*name) => {}
            _ => return Err("unreviewed_kernel_action".into()),
        }
    }
    if !pending.is_empty() {
        return Err("incomplete_kernel_plan".into());
    }
    Ok(())
}

pub(super) async fn run(apply: bool) -> Result<Value> {
    let allowed = candidates().await?;
    let mut plan = Images::new();
    if !allowed.is_empty() {
        if !command::run("/usr/bin/dpkg", ["--audit"])
            .await?
            .trim()
            .is_empty()
        {
            return Err("incomplete_dpkg_state".into());
        }
        let mut args = removal_args(&allowed);
        args.insert(0, "--simulate".into());
        for line in command::run(APT, args).await?.lines() {
            let mut fields = line.split_ascii_whitespace();
            match fields.next() {
                Some("Remv") => {
                    let name = fields
                        .next()
                        .filter(|s| allowed.contains(*s))
                        .ok_or("unexpected_kernel_removal")?;
                    plan.insert(name.to_owned());
                }
                Some("Purg" | "Inst" | "Conf") => {
                    return Err("unexpected_kernel_action".into());
                }
                _ => {}
            }
        }
    }
    if apply && !plan.is_empty() {
        let before = installed().await?;
        let hook = format!(
            "DPkg::Pre-Install-Pkgs::={TOOL} cleanup check-kernels {}",
            plan.iter().cloned().collect::<Vec<_>>().join(" ")
        );
        let mut args = vec![
            "--assume-yes".into(),
            "-o".into(),
            hook,
            "-o".into(),
            format!("DPkg::Tools::Options::{TOOL}::Version=3"),
        ];
        args.extend(removal_args(&plan));
        let (status, _) =
            command::capture_with_timeout(APT, args, false, Duration::from_secs(1200))
                .await?;
        if !status.success() {
            return Err("kernel_removal_failed".into());
        }
        let after = installed().await?;
        let wanted = before
            .into_iter()
            .filter(|(_, image)| !plan.contains(&package(&image.version)))
            .collect::<BTreeMap<_, _>>();
        if after != wanted
            || !command::run("/usr/bin/dpkg", ["--audit"])
                .await?
                .trim()
                .is_empty()
        {
            return Err("kernel_verification_failed".into());
        }
        let running = running()?;
        let (_, spare) = after
            .range(..version(&running)?)
            .next_back()
            .ok_or("missing_reserve_kernel")?;
        check_boot([&running, &spare.version]).await?;
    }
    Ok(json!({"kernels":plan,"removed":if apply {plan.len()}else{0}}))
}
