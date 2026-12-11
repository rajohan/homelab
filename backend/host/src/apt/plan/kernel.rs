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

static DEBIAN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^linux-image-((?:cloud-|rt-)?(?:amd64|arm64))$").unwrap()
});
static DEBIAN_VERSION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([0-9]+\.[0-9]+)\.([0-9]+)-[0-9]+(?:\+deb[0-9]+u[0-9]+)?$").unwrap()
});
static DEBIAN_PART: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^linux-image-([0-9]+\.[0-9]+\.[0-9]+)\+deb[0-9]+(?:\.[0-9]+)?-(.+)$")
        .unwrap()
});
static UBUNTU: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^linux-(?:image-|headers-)?generic$").unwrap());
static UBUNTU_VERSION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([0-9]+\.[0-9]+\.[0-9]+)-([0-9]+)\.[0-9]+$").unwrap());
static UBUNTU_KIND: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^linux-(?:image|modules|modules-extra|headers|main-modules-[a-z0-9]+)(?:-generic)?$",
    )
    .unwrap()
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
            && pve_image(
                root,
                &c.name,
                &format!("proxmox-kernel-{}-pve", req.available),
            )
            && origins.is_subset(root_origins)
            && root_origins.is_subset(&trusted_indexes(list, "Proxmox", None))
            && installed(&prior).await?.is_some_and(|(v, a, _)| {
                v == req.installed && a == part["Architecture"]
            }));
    }
    if let Some(m) = DEBIAN.captures(base) {
        return debian(req, c, &m[1], root, part, root_origins, origins, list).await;
    }
    if UBUNTU.is_match(base) {
        return ubuntu(req, c, part, root_origins, origins, list).await;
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

/// Proxmox's kernel metapackage depends on the new ABI's signed image, with the unsigned
/// image of the same ABI as its one alternative. APT takes the first alternative it can
/// install, and the plan has already shown it takes the signed one, so that group names the
/// signed image as firmly as a plain dependency would. Any other alternative still needs
/// review.
fn pve_image(root: &Fields, signed: &str, unsigned: &str) -> bool {
    ["Depends", "Pre-Depends"]
        .into_iter()
        .filter_map(|k| root.get(k))
        .flat_map(|v| v.split(','))
        .any(|group| {
            let names = group
                .split('|')
                .map(|a| a.split_whitespace().next().unwrap_or(""))
                .collect::<Vec<_>>();
            names == [signed] || names == [signed, unsigned]
        })
}

/// Debian's kernel metapackage depends on exactly one image named after the new ABI.
/// It qualifies when it replaces the installed image of the same flavour and series.
#[allow(clippy::too_many_arguments)]
async fn debian(
    req: &Request,
    c: &Change,
    flavour: &str,
    root: &Fields,
    part: &Fields,
    root_origins: &BTreeSet<String>,
    origins: &BTreeSet<String>,
    list: &str,
) -> Result<bool> {
    let (Some(old), Some(new), Some(image)) = (
        DEBIAN_VERSION.captures(&req.installed),
        DEBIAN_VERSION.captures(&req.available),
        DEBIAN_PART.captures(&c.name),
    ) else {
        return Ok(false);
    };
    let upstream = format!("{}.{}", &new[1], &new[2]);
    let (name, _) = source(part);
    if old[1] != new[1]
        || old[2] == new[2]
        || image[1] != upstream
        || &image[2] != flavour
        || root["Architecture"] != part["Architecture"]
        || !name.starts_with("linux-signed-")
        || source(root).0 != name
        || !hard_dependencies(root).any(|n| n == c.name)
        || !origins.is_subset(root_origins)
        || !root_origins.is_subset(&trusted_indexes(list, "Debian", None))
    {
        return Ok(false);
    }
    // The installed metapackage names the image this one replaces.
    let (status, depends) = command::capture(
        "/usr/bin/dpkg-query",
        ["--show", "--showformat=${Depends}", "--", req.name.as_str()],
        false,
    )
    .await?;
    if !status.success() {
        return Ok(false);
    }
    let previous = format!("{}.{}", &old[1], &old[2]);
    let Some(prior) = depends
        .split(',')
        .filter(|g| !g.contains('|'))
        .filter_map(|g| g.split_whitespace().next())
        .find(|n| {
            DEBIAN_PART
                .captures(n)
                .is_some_and(|m| m[1] == previous && &m[2] == flavour)
        })
    else {
        return Ok(false);
    };
    let prior = format!("{prior}:{}", part["Architecture"]);
    Ok(installed(&req.name)
        .await?
        .is_some_and(|(v, _, src)| v == req.installed && src == name)
        && installed(&prior).await?.is_some_and(|(v, a, src)| {
            v == req.installed && a == part["Architecture"] && src == name
        }))
}

/// Ubuntu's generic metapackages pull the image, modules and headers of the new ABI.
/// Each one qualifies when the same package of the installed ABI is present.
async fn ubuntu(
    req: &Request,
    c: &Change,
    part: &Fields,
    root_origins: &BTreeSet<String>,
    origins: &BTreeSet<String>,
    list: &str,
) -> Result<bool> {
    let (Some(old), Some(new)) = (
        UBUNTU_VERSION.captures(&req.installed),
        UBUNTU_VERSION.captures(&req.available),
    ) else {
        return Ok(false);
    };
    let abi = format!("-{}-{}", &new[1], &new[2]);
    let previous = format!("-{}-{}", &old[1], &old[2]);
    let trusted = trusted_indexes(list, "Ubuntu", None);
    let (name, built) = source(part);
    if old[1] != new[1]
        || old[2] == new[2]
        || c.name.matches(&abi).count() != 1
        || !UBUNTU_KIND.is_match(&c.name.replacen(&abi, "", 1))
        || !matches!(name, "linux" | "linux-signed" | "linux-main-signed")
        || built != req.available
        || !root_origins.is_subset(&trusted)
        || !origins.is_subset(&trusted)
    {
        return Ok(false);
    }
    let prior = format!(
        "{}:{}",
        c.name.replacen(&abi, &previous, 1),
        part["Architecture"]
    );
    Ok(installed(&req.name)
        .await?
        .is_some_and(|(v, _, src)| v == req.installed && src == "linux-meta")
        && installed(&prior).await?.is_some_and(|(v, a, src)| {
            v == req.installed && a == part["Architecture"] && src == name
        }))
}
