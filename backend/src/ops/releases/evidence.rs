use super::*;
use crate::ops::updates::regex;

pub(super) fn hash(v: &Value, len: usize) -> bool {
    v.as_str().is_some_and(|s| {
        s.len() == len
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}
fn shape(v: &Value, required: &[&str], optional: &[&str]) -> bool {
    v.as_object().is_some_and(|o| {
        required.iter().all(|k| o.contains_key(*k))
            && o.keys()
                .all(|k| required.contains(&k.as_str()) || optional.contains(&k.as_str()))
    })
}
fn is_version(v: &Value) -> bool {
    v.as_str()
        .is_some_and(|s| regex!(r"^[0-9]+\.[0-9]+\.[0-9]+\z").is_match(s))
}
pub(super) fn repository(v: &str) -> bool {
    regex!(r"^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,99}/[a-zA-Z0-9][a-zA-Z0-9_.-]{0,99}\z")
        .is_match(v)
}
fn container(v: &Value) -> bool {
    shape(
        v,
        &["id", "image", "imageId", "running", "health"],
        &["name", "authSchema", "dashboardSchema"],
    ) && hash(&v["id"], 64)
        && ["authSchema", "dashboardSchema"]
            .iter()
            .all(|s| v[s].is_null() || hash(&v[s], 64))
        && v["imageId"]
            .as_str()
            .is_some_and(|s| regex!(r"^sha256:[a-f0-9]{64}\z").is_match(s))
        && v["image"]
            .as_str()
            .is_some_and(|s| s.encode_utf16().count() <= 500)
        && v["running"].is_boolean()
        && (v["health"].is_null()
            || matches!(
                v["health"].as_str(),
                Some("healthy" | "unhealthy" | "starting")
            ))
        && v.get("name").is_none_or(|n| {
            n.as_str().is_some_and(|s| {
                regex!(r"^[A-Za-z0-9][A-Za-z0-9_.-]{0,199}\z").is_match(s)
            })
        })
}
pub(super) fn observation(v: &Value) -> bool {
    shape(
        v,
        &[
            "targetHash",
            "composeHash",
            "configHash",
            "browserHash",
            "containers",
            "units",
        ],
        &["codeHash"],
    ) && ["targetHash", "composeHash", "configHash"]
        .iter()
        .all(|k| hash(&v[k], 64))
        && (v["browserHash"].is_null() || hash(&v["browserHash"], 64))
        && v.get("codeHash").is_none_or(|v| hash(v, 64))
        && v["containers"]
            .as_object()
            .is_some_and(|m| m.values().all(container))
        && v["units"].as_object().is_some_and(|m| {
            m.values().all(|u| {
                shape(u, &["active", "invocation"], &[])
                    && matches!(
                        u["active"].as_str(),
                        Some("active" | "failed" | "inactive")
                    )
                    && (u["invocation"] == "" || hash(&u["invocation"], 32))
            })
        })
}
fn release(v: &Value) -> bool {
    shape(
        v,
        &["repository", "version", "revision", "images"],
        &["dashboardSchema", "authSchema"],
    ) && ["dashboardSchema", "authSchema"]
        .iter()
        .all(|s| v.get(s).is_none_or(|h| hash(h, 64)))
        && v["repository"].as_str().is_some_and(repository)
        && is_version(&v["version"])
        && hash(&v["revision"], 40)
        && v["images"].as_array().is_some_and(|images| {
            (2..=6).contains(&images.len())
                && images.iter().all(|im| {
                    shape(im, &["app", "reference"], &[])
                        && matches!(
                            im["app"].as_str(),
                            Some(
                                "auth"
                                    | "dashboard"
                                    | "mira"
                                    | "mira-browser"
                                    | "mira-browser-proxy"
                                    | "code-check"
                                    | homelab_versions::LEGACY_CODE_CHECK_ROLE
                            )
                        )
                        && im["reference"]
                            .as_str()
                            .is_some_and(|s| s.encode_utf16().count() <= 500)
                })
        })
}
pub(super) fn plan(v: &Value) -> bool {
    shape(
        v,
        &["configuration", "release", "expected"],
        &["inventory", "authExpected"],
    ) && hash(&v["configuration"], 64)
        && release(&v["release"])
        && observation(&v["expected"])
        && v.get("authExpected").is_none_or(observation)
        && v.get("inventory").is_none_or(|items| {
            items.as_array().is_some_and(|a| {
                a.iter().all(|i| {
                    ["snapshot", "capturedAt", "name", "id", "installed"]
                        .iter()
                        .all(|k| i[k].is_string())
                })
            })
        })
}
pub(super) fn publication(v: &Value) -> bool {
    shape(v, &["configuration", "publication"], &[])
        && shape(&v["publication"], &["version", "state", "buildUrl"], &[])
        && v["configuration"].is_string()
        && v["publication"]["version"].is_string()
        && matches!(
            v["publication"]["state"].as_str(),
            Some("publishing" | "failed" | "unverified")
        )
        && (v["publication"]["buildUrl"].is_null()
            || v["publication"]["buildUrl"].is_string())
}
pub(super) fn receipt(v: &Value) -> bool {
    if !v["id"]
        .as_str()
        .is_some_and(|s| uuid::Uuid::parse_str(s).is_ok())
    {
        return false;
    }
    if v["state"] == "absent" {
        return shape(v, &["id", "state"], &[]);
    }
    matches!(
        v["state"].as_str(),
        Some("running" | "succeeded" | "failed" | "unknown")
    ) && hash(&v["requestHash"], 64)
        && v["updatedAt"].is_number()
        && v["changesStarted"].is_boolean()
        && v["migrationStarted"].is_boolean()
        && matches!(
            v["phase"].as_str(),
            Some(
                "accepted"
                    | "checking"
                    | "pulling"
                    | "stopping"
                    | "backup"
                    | "configuring"
                    | "migrating"
                    | "starting"
                    | "verifying"
                    | "complete"
                    | "failed"
            )
        )
        && v.get("code").is_none_or(|c| {
            c.as_str()
                .is_some_and(|s| regex!(r"^[a-z_]{1,64}\z").is_match(s))
        })
        // Auth's reason for refusing its configuration names a setting, never its value.
        && v.get("reason").is_none_or(|r| {
            r.as_str().is_some_and(|s| {
                s.len() <= 300 && regex!(r"^HOMELAB_AUTH_[A-Z0-9_]+ [ -~]+\z").is_match(s)
            })
        })
        && v.get("recovered").is_none_or(Value::is_boolean)
        && v.get("version").is_none_or(is_version)
        && v.get("revision").is_none_or(|r| hash(r, 40))
        && v.get("containers")
            .is_none_or(|c| c.as_object().is_some_and(|m| m.values().all(container)))
}
pub(super) fn progress(v: &Value) -> bool {
    shape(
        v,
        &["stage", "submitted"],
        &["authAlreadyCurrent", "auth", "main"],
    ) && matches!(v["stage"].as_str(), Some("auth" | "main"))
        && v["submitted"].is_boolean()
        && v.get("authAlreadyCurrent").is_none_or(|b| b == true)
        && ["auth", "main"]
            .iter()
            .all(|k| v.get(k).is_none_or(receipt))
}

pub(super) fn intent(
    id: Uuid,
    target: &config::Recipe,
    release: &Value,
    expected: &Value,
) -> Value {
    json!({"id":id,"target":target,"release":release,"expected":expected})
}

pub(super) fn complete(
    id: Uuid,
    target: &config::Recipe,
    release: &Value,
    expected: &Value,
    r: &Value,
) -> bool {
    receipt(r)
        && r["state"] == "succeeded"
        && r["phase"] == "complete"
        && r["migrationStarted"] == true
        && r["id"] == id.to_string()
        && r["version"] == release["version"]
        && r["revision"] == release["revision"]
        && r["requestHash"] == digest(&intent(id, target, release, expected))
        && target.services.iter().all(|s| {
            let c = &r["containers"][&s.name];
            c["running"] == true
                && c["health"] == "healthy"
                && release["images"].as_array().is_some_and(|a| {
                    a.iter()
                        .any(|i| i["app"] == s.app && i["reference"] == c["image"])
                })
        })
}

/// Health probes can change while draining. Image, process, configuration and unit identities must still match.
pub(super) fn same_preflight(left: &Value, right: &Value) -> bool {
    fn comparable(v: &Value) -> Value {
        let mut v = v.clone();
        if let Some(containers) = v["containers"].as_object_mut() {
            for c in containers.values_mut() {
                if let Some(fields) = c.as_object_mut() {
                    fields.remove("health");
                }
            }
        }
        v
    }
    comparable(left) == comparable(right)
}

/// The host journal and the previous coordinator hash sorted, compact JSON.
/// JavaScript enumerates array-index keys first, even on a sorted object.
pub(super) fn digest(v: &Value) -> String {
    use serde::ser::{SerializeMap, SerializeSeq};
    struct Sorted<'a>(&'a Value);
    impl serde::Serialize for Sorted<'_> {
        fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            match self.0 {
                Value::Array(rows) => {
                    let mut seq = s.serialize_seq(Some(rows.len()))?;
                    for row in rows {
                        seq.serialize_element(&Sorted(row))?;
                    }
                    seq.end()
                }
                Value::Object(map) => {
                    fn index(s: &str) -> Option<u32> {
                        s.parse::<u32>()
                            .ok()
                            .filter(|v| *v < u32::MAX && s == v.to_string())
                    }
                    let mut entries = map.iter().collect::<Vec<_>>();
                    entries.sort_unstable_by(|(a, _), (b, _)| {
                        match (index(a), index(b)) {
                            (Some(x), Some(y)) => x.cmp(&y),
                            (Some(_), None) => std::cmp::Ordering::Less,
                            (None, Some(_)) => std::cmp::Ordering::Greater,
                            (None, None) => a.encode_utf16().cmp(b.encode_utf16()),
                        }
                    });
                    let mut object = s.serialize_map(Some(entries.len()))?;
                    for (k, v) in entries {
                        object.serialize_entry(k, &Sorted(v))?;
                    }
                    object.end()
                }
                scalar => scalar.serialize(s),
            }
        }
    }
    sha256(&serde_json::to_vec(&Sorted(v)).expect("JSON evidence"))
}
