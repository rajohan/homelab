use super::{Error, failed, numeric, upstream};
use serde::Deserialize;
use std::collections::BTreeMap;
mod url;

#[derive(Deserialize)]
struct Build {
    architecture: String,
    url: String,
}
#[derive(Deserialize)]
struct Runtime {
    version: String,
    builds: Vec<Build>,
}

/// Only fetch CABs listed by Microsoft's catalog for the exact fixed x64 runtime.
pub(super) async fn catalog() -> Result<BTreeMap<String, String>, Error> {
    let rows: Vec<Runtime> = serde_json::from_value(
        upstream(
            "https://developer.microsoft.com/microsoft-edge/api/webview2",
            262_144,
        )
        .await?,
    )?;
    let mut urls = BTreeMap::new();
    for Runtime { version, builds } in rows {
        if numeric(&version).is_none() || version.split('.').count() != 4 {
            return Err(failed());
        }
        for build in builds.into_iter().filter(|b| b.architecture == "x64") {
            if !url::valid(&version, &build.url)
                || urls.insert(version.clone(), build.url).is_some()
            {
                return Err(failed());
            }
        }
    }
    Ok(urls)
}
