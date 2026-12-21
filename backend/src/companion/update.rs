use crate::{Error, ops::releases::inventory};
use chrono::Utc;
use homelab_versions::product;
use serde_json::{Value, json};
use sqlx::PgConnection;

pub(super) async fn download(db: &mut PgConnection) -> Result<Value, Error> {
    let Some(sample) = inventory::current(db).await? else {
        return Ok(json!(super::output::Download {
            download: None,
            expires_at: None
        }));
    };
    Ok(json!(super::output::Download {
        download: if sample.value["verified"] == true {
            serde_json::from_value(sample.value["computer"].clone())?
        } else {
            None
        },
        expires_at: Some(sample.expires)
    }))
}

fn hash(v: &Value, n: usize) -> bool {
    v.as_str().is_some_and(|s| {
        s.len() == n
            && s.bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    })
}

fn selected(sample: &inventory::Sample, include_prereleases: bool) -> Option<&Value> {
    let stable = &sample.value;
    if !include_prereleases {
        return Some(stable);
    }
    // A missing index or a failed lookup is not evidence that the PC is current.
    let Some(newest) = stable["prereleases"].as_array()?.first() else {
        return Some(stable);
    };
    let preview = sample.computer_prerelease.as_ref()?;
    let version = product::parse(newest.as_str()?)?;
    (version.build != product::STABLE
        && version > product::parse(stable["version"].as_str()?)?
        && preview["version"] == *newest)
        .then_some(preview)
}

pub(super) async fn receipt(
    db: &mut PgConnection,
    detail: bool,
    include_prereleases: bool,
) -> Result<Value, Error> {
    let Some(sample) = inventory::current(db).await? else {
        return Ok(json!({"update":null}));
    };
    let valid = (sample.expires - Utc::now())
        .num_milliseconds()
        .min(300_000);
    let repo = &sample.repository;
    let Some(release) = selected(&sample, include_prereleases) else {
        return Ok(json!({"update":null}));
    };
    if valid <= 0 {
        return Ok(json!({"update":null}));
    }
    let file = &release["computer"];
    if release["verified"] == true
        && file["version"] == release["version"]
        && file["revision"] == release["revision"]
        && hash(&file["revision"], 40)
        && hash(&file["sha256"], 64)
        && file["size"]
            .as_i64()
            .is_some_and(|size| (1..=536870912).contains(&size))
    {
        return Ok(
            json!({"update":{"repository":repo,"version":file["version"],"revision":file["revision"],"size":file["size"],"sha256":file["sha256"],"validForMs":valid}}),
        );
    }
    if !detail {
        return Ok(json!({"update":null}));
    }
    let state = inventory::missing_artifact_status(release);
    Ok(json!({"update":null,"version":release["version"],"status":state}))
}
