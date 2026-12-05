use super::{Package, Result, command, read_policies};
use std::collections::{BTreeMap, HashSet};

pub(super) fn server_major(package: &str) -> Option<u32> {
    package.strip_prefix("postgresql-")?.parse().ok()
}

/// Debian packages each PostgreSQL major separately. Only an existing cluster needs a migration.
pub(super) async fn migrations(
    installed: &BTreeMap<String, (String, bool)>,
    arch: &str,
) -> Result<Vec<Package>> {
    let clusters =
        command::run("/usr/bin/pg_lsclusters", ["--no-header", "--start-conf"]).await?;
    let active = clusters
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let major = fields.next()?.parse::<u32>().ok()?;
            let name = fields.next()?;
            let _port = fields.next()?;
            let state = fields.next()?;
            (state.starts_with("online") || state.ends_with(",auto"))
                .then_some((major, name))
        })
        .collect::<Vec<_>>();
    let Some(oldest) = active.iter().map(|(major, _)| *major).min() else {
        return Ok(Vec::new());
    };
    let names = command::run("/usr/bin/apt-cache", ["pkgnames", "postgresql-"]).await?;
    let newer = names
        .lines()
        .filter(|name| server_major(name).is_some_and(|major| major > oldest))
        .map(|name| format!("{name}:{arch}"))
        .collect::<Vec<_>>();
    if newer.is_empty() {
        return Ok(Vec::new());
    }
    let data = command::run(
        "/usr/bin/apt-cache",
        std::iter::once("policy").chain(newer.iter().map(String::as_str)),
    )
    .await?;
    let latest = read_policies(&data, &HashSet::new(), arch)?
        .into_iter()
        .filter_map(|(key, policy)| {
            let major = server_major(key.split_once(':')?.0)?;
            let version = policy.candidate?;
            let version = version
                .split_once(':')
                .map_or(version.as_str(), |(_, value)| value);
            let upstream = version.split(['-', '+']).next()?;
            let (series, minor) = upstream.split_once('.')?;
            (series.parse::<u32>().ok()? == major
                && !minor.is_empty()
                && minor.bytes().all(|b| b.is_ascii_digit()))
            .then(|| (major, upstream.to_owned()))
        })
        .max_by_key(|(major, _)| *major);
    let Some((latest, available)) = latest else {
        return Ok(Vec::new());
    };
    let mut items = Vec::new();
    for (major, name) in active {
        if latest <= major {
            continue;
        }
        let key = format!("postgresql-{major}:{arch}");
        let (installed, _) = installed
            .get(&key)
            .ok_or("Missing cluster server package")?;
        // This family is outside the installable apt: namespace. A cluster migration needs an operator.
        items.push(Package {
            id: format!("postgresql:cluster:{major}:{name}"),
            name: format!("PostgreSQL {major}/{name} (manual major upgrade)"),
            kind: "os",
            installed: installed.clone(),
            available: Some(available.clone()),
            status: "available",
            held: false,
            security: false,
        });
    }
    Ok(items)
}
