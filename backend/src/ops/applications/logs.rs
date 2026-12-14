use super::*;
use crate::ops::logs::{Cursor, Period, page, search_query};
use schemars::{JsonSchema, schema_for};

fn label(s: &str) -> bool {
    !s.is_empty()
        && (s.as_bytes()[0].is_ascii_alphabetic() || s.starts_with('_'))
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
fn label_value(s: &str) -> bool {
    !s.is_empty() && s.encode_utf16().count() <= 160
}
impl LogSettings {
    pub(super) fn validate(&self) -> Result<(), Error> {
        let conflicting =
            |s: &str| !label(s) || self.labels.contains_key(s) || s == self.service_label;
        if !(1..=8).contains(&self.labels.len())
            || self
                .labels
                .iter()
                .any(|(k, v)| !label(k) || !label_value(v))
            || !label(&self.service_label)
            || self.labels.contains_key(&self.service_label)
            || self.service_prefix.encode_utf16().count() > 80
            || self.project_label.as_deref().is_some_and(conflicting)
        {
            return Err(config_error());
        }
        Ok(())
    }
    fn selector(&self, app: &App, search: &str) -> String {
        let mut current = self.labels.clone();
        if let Some(k) = &self.project_label {
            current.insert(k.clone(), app.project.clone());
        }
        let service = if self.service_value == Some(ServiceValue::Service) {
            &app.name
        } else {
            &app.container_name
        };
        current.insert(
            self.service_label.clone(),
            format!("{}{service}", self.service_prefix),
        );
        let labels = current
            .iter()
            .map(|(k, v)| format!("{k}={}", json!(v)))
            .collect::<Vec<_>>();
        search_query(&labels, search)
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Input {
    host: String,
    container: String,
    #[serde(default)]
    range: Period,
    #[serde(default)]
    search: String,
    cursor: Option<Cursor>,
}
pub(in crate::ops) fn schema() -> Value {
    json!(schema_for!(Input))
}
#[derive(Deserialize, Serialize, JsonSchema)]
pub(in crate::ops) struct Entry {
    id: String,
    timestamp: String,
    message: String,
    level: String,
}

pub(in crate::ops) async fn list(pool: &PgPool, input: Value) -> Result<Value, Error> {
    let input: Input = serde_json::from_value(input)?;
    if !host(&input.host)
        || !sha(&input.container)
        || input.search.encode_utf16().count() > 160
    {
        return Err(Error::bad("Invalid application log selection."));
    }
    let targets = targets()?;
    let cfg = targets.iter().find(|t| t.id == input.host);
    let unavailable = || {
        Error::precondition("Application logs have not been configured for this host.")
    };
    let target = cfg.ok_or_else(unavailable)?;
    let logs = target.logs.as_ref().ok_or_else(unavailable)?;
    let endpoint = http::Endpoint::optional("LOGS")?.ok_or_else(unavailable)?;
    let (inventory, _) = snapshot(&mut *pool.acquire().await?, &targets).await?;
    let app = inventory
        .as_ref()
        .and_then(|i| i.hosts.iter().find(|h| h.id == input.host))
        .and_then(|h| {
            h.applications
                .iter()
                .find(|a| a.container_id == input.container)
        })
        .ok_or_else(|| {
            Error::missing("This application is not in the managed inventory.")
        })?;
    if logs.service_value == Some(ServiceValue::Service)
        && logs.project_label.is_none()
        && target.projects.len() > 1
    {
        return Err(Error::precondition(
            "Service logs cover multiple projects; configure a project log label.",
        ));
    }
    let query = logs.selector(app, &input.search);
    let (rows, next_cursor) = page(&endpoint, &query, &input.range, input.cursor).await?;
    let entries = rows
        .into_iter()
        .map(|row| Entry {
            level: row.level().to_owned(),
            id: row.id,
            timestamp: row.timestamp,
            message: row.message,
        })
        .collect();
    Ok(json!(crate::ops::responses::applications::LogPage {
        entries,
        next_cursor
    }))
}
