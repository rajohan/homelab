use crate::{Error, ops::releases::inventory};
use chrono::Utc;
use regex::Regex;
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::sync::LazyLock;

static VERSION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,4}\z").expect("release version syntax")
});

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

pub(super) async fn receipt(db: &mut PgConnection, detail: bool) -> Result<Value, Error> {
    let Some(sample) = inventory::current(db).await? else {
        return Ok(json!({"update":null}));
    };
    let valid = (sample.expires - Utc::now())
        .num_milliseconds()
        .min(300_000);
    let repo = sample.repository;
    let release = sample.value;
    if valid <= 0 {
        return Ok(json!({"update":null}));
    }
    let file = &release["computer"];
    if release["verified"] == true
        && file["version"]
            .as_str()
            .is_some_and(|s| VERSION.is_match(s))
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
    if !detail
        || !release["version"]
            .as_str()
            .is_some_and(|s| VERSION.is_match(s))
    {
        return Ok(json!({"update":null}));
    }
    let state = inventory::missing_artifact_status(&release);
    Ok(json!({"update":null,"version":release["version"],"status":state}))
}
