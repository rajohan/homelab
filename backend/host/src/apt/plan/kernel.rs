//! A new kernel ABI can introduce a different binary package name. Check the
//! installed predecessor and the publisher before including it automatically.
use super::*;

static PVE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^proxmox-kernel-([0-9]+\.[0-9]+)$").unwrap());
static PVE_VERSION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([0-9]+\.[0-9]+)\.[0-9]+-[0-9]+$").unwrap());
static RPI: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^linux-(?:(?:base|headers|image)-rpi-(?:2712|v8)|libc-dev)$").unwrap()
});
static RPI_VERSION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([0-9]+:)?([0-9]+\.[0-9]+\.[0-9]+)-[0-9]+\+rpt[0-9]+$").unwrap()
});
static RPI_PART: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^linux-(?:(?:base|headers|image)-([0-9.]+)\+rpt-rpi-(?:2712|v8)|headers-([0-9.]+)\+rpt-common-rpi|kbuild-([0-9.]+)\+rpt)$").unwrap()
});

fn source(fields: &Fields) -> (&str, &str) {
    let raw = fields.get("Source").unwrap_or(&fields["Package"]);
    raw.split_once(" (")
        .and_then(|(n, v)| Some((n, v.strip_suffix(')')?)))
        .unwrap_or((raw, &fields["Version"]))
}

pub(super) async fn successor(
    req: &Request,
    c: &Change,
    root: &Fields,
    part: &Fields,
    root_origins: &BTreeSet<String>,
    origins: &BTreeSet<String>,
    list: &str,
) -> Result<bool> {
    let (base, _) = package_id(&req.name)?;
    if origins.is_empty() || root_origins.is_empty() || c.candidate != req.available {
        return Ok(false);
    }
    let qualified = |n: &str| format!("{n}:{}", part["Architecture"]);
    if let Some(m) = PVE.captures(base) {
        let series = &m[1];
        let same_series = [&req.installed, &req.available]
            .iter()
            .all(|v| PVE_VERSION.captures(v).is_some_and(|m| &m[1] == series));
        let prior = qualified(&format!("proxmox-kernel-{}-pve-signed", req.installed));
        return Ok(same_series
            && root["Architecture"] == part["Architecture"]
            && c.name == format!("proxmox-kernel-{}-pve-signed", req.available)
            && source(part).0 == format!("proxmox-kernel-signed-{series}")
            && hard_dependencies(root).any(|n| n == c.name)
            && origins.is_subset(root_origins)
            && root_origins.is_subset(&trusted_indexes(list, "Proxmox", None))
            && installed(&prior).await?.is_some_and(|(v, a, _)| {
                v == req.installed && a == part["Architecture"]
            }));
    }
    if !RPI.is_match(base) {
        return Ok(false);
    }
    let (Some(old), Some(new), Some(component)) = (
        RPI_VERSION.captures(&req.installed),
        RPI_VERSION.captures(&req.available),
        RPI_PART.captures(&c.name),
    ) else {
        return Ok(false);
    };
    let upstream = &new[2];
    let kernel = component
        .iter()
        .skip(1)
        .flatten()
        .next()
        .map(|m| m.as_str());
    let trusted = trusted_indexes(
        list,
        "Raspberry Pi Foundation",
        Some("archive.raspberrypi.com"),
    );
    if kernel != Some(upstream)
        || old.get(1).map(|m| m.as_str()) != new.get(1).map(|m| m.as_str())
        || &old[2] == upstream
        || !root_origins.is_subset(&trusted)
        || !origins.is_subset(&trusted)
        || [root, part]
            .iter()
            .any(|m| source(m) != ("linux", req.available.as_str()))
    {
        return Ok(false);
    }
    let prior = qualified(&c.name.replacen(
        &format!("{upstream}+rpt"),
        &format!("{}+rpt", &old[2]),
        1,
    ));
    Ok(installed(&req.name)
        .await?
        .is_some_and(|(v, _, src)| v == req.installed && src == "linux")
        && installed(&prior).await?.is_some_and(|(v, a, src)| {
            v == req.installed && a == part["Architecture"] && src == "linux"
        }))
}
