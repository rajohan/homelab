use super::*;
use std::collections::HashMap;

pub(super) struct Replacement<'a> {
    pub source: &'a str,
    pub expected: &'a Value,
    pub receipt: &'a Value,
    pub at_confirmation: &'a Value,
}
impl Replacement<'_> {
    /// Called in the same fenced transaction that accepts the host receipt.
    pub async fn record(&self, tx: &mut Transaction<'_, Postgres>) -> Result<(), Error> {
        for key in [
            format!("updates:{}", self.source),
            format!("updates.resolved:{}", self.source),
        ] {
            let record: Option<Value> = sqlx::query_scalar(
                "SELECT value FROM operation_snapshots WHERE key=$1 FOR UPDATE",
            )
            .bind(&key)
            .fetch_optional(&mut **tx)
            .await?;
            let Some(mut report) = record else { continue };
            if self.update(&key, &mut report)? {
                sqlx::query("UPDATE operation_snapshots SET value=$2,captured_at=greatest(captured_at,now()) WHERE key=$1")
                    .bind(&key).bind(report).execute(&mut **tx).await?;
                crate::events::append(tx, "system:operations", "updates.observed", &key)
                    .await?;
            }
        }
        Ok(())
    }
    fn update(&self, key: &str, report: &mut Value) -> Result<bool, Error> {
        let at = &report["capturedAt"];
        let admission: Vec<_> = self
            .at_confirmation
            .as_array()
            .into_iter()
            .flatten()
            .filter(|a| a["snapshot"] == key && a["capturedAt"] == *at)
            .collect();
        let items = report["items"]
            .as_array_mut()
            .ok_or_else(|| Error::precondition("The source inventory is incomplete."))?;
        let mut count = HashMap::new();
        for i in items.iter().filter(|i| i["kind"] == "container") {
            if let Some(name) = i["name"].as_str() {
                *count.entry(name.to_owned()).or_insert(0usize) += 1;
            }
        }
        let containers = self.expected["containers"]
            .as_object()
            .ok_or_else(|| Error::conflict("Incomplete deployment evidence."))?;
        let mut touched = false;
        for item in items.iter_mut().filter(|i| i["kind"] == "container") {
            let Some(name) = item["name"].as_str() else {
                continue;
            };
            let original = count.get(name) == Some(&1)
                && admission.iter().any(|v| {
                    v["name"] == name
                        && v["id"] == item["id"]
                        && v["installed"] == item["installed"]
                });
            let identity = |c: &Value| {
                c["id"].as_str().is_some_and(|id| {
                    item["id"].as_str().and_then(|s| s.strip_prefix("docker:"))
                        == Some(id)
                }) && c["imageId"] == item["installed"]
            };
            let after = containers.iter().find_map(|(service, before)| {
                let after = &self.receipt["containers"][service];
                (!after.is_null()
                    && (identity(before)
                        || identity(after)
                        || original && before["name"] == name && after["name"] == name))
                    .then_some(after)
            });
            let Some(c) = after else { continue };
            let newer = preserve_candidate(item, c, &self.receipt["version"]);
            item["id"] = format!(
                "docker:{}",
                c["id"]
                    .as_str()
                    .ok_or_else(|| Error::conflict("Incomplete container identity."))?
            )
            .into();
            item["installed"] = c["imageId"].clone();
            item["installedVersion"] = self.receipt["version"].clone();
            item["image"] = c["image"].clone();
            item["pinned"] = true.into();
            if !newer {
                item["available"] = c["imageId"].clone();
                item["availableVersion"] = self.receipt["version"].clone();
                item["availableImage"] = c["image"].clone();
                item["candidateVerified"] = true.into();
            }
            item["status"] = if newer { "available" } else { "current" }.into();
            touched = true;
        }
        Ok(touched)
    }
}
fn preserve_candidate(item: &Value, after: &Value, version: &Value) -> bool {
    if item["candidateVerified"] != true
        || item["availableImage"].as_str().is_none_or(str::is_empty)
        || item["availableImage"] == after["image"]
        || item["available"] == after["imageId"]
    {
        return false;
    }
    let parse = |v: &Value| {
        v.as_str()
            .and_then(|s| semver::Version::parse(s.trim_start_matches('v')).ok())
    };
    match (parse(&item["availableVersion"]), parse(version)) {
        (Some(candidate), Some(installed)) => {
            !candidate.cmp_precedence(&installed).is_lt()
        }
        _ => true,
    }
}
