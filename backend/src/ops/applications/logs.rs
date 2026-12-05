use super::*;
use schemars::{JsonSchema, schema_for};
use std::collections::HashMap;

fn label(s: &str) -> bool {
    !s.is_empty()
        && (s.as_bytes()[0].is_ascii_alphabetic() || s.starts_with('_'))
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
fn label_value(s: &str) -> bool {
    !s.is_empty() && s.encode_utf16().count() <= 160
}
impl LogSettings {
    pub(super) fn validate(&self, projects: &[String]) -> Result<(), Error> {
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
        if let Some(l) = &self.legacy {
            let mut names = HashSet::new();
            let mut values = HashSet::new();
            if self.service_value == Some(ServiceValue::Service)
                || conflicting(&l.service_label)
                || self.project_label.as_ref() == Some(&l.service_label)
                || l.until > Utc::now()
                || !(1..=100).contains(&l.services.len())
                || l.services.iter().any(|s| {
                    !projects.contains(&s.project)
                        || !project(&s.service)
                        || !label_value(&s.value)
                        || !names.insert((&s.project, &s.service))
                        || !values.insert(&s.value)
                })
            {
                return Err(config_error());
            }
        }
        Ok(())
    }
    fn selectors(&self, app: &App) -> (Labels, Option<Historical>) {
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
        let old = self.legacy.as_ref().and_then(|l| {
            let mapping = l
                .services
                .iter()
                .find(|m| m.project == app.project && m.service == app.name)?;
            let mut labels = self.labels.clone();
            labels.insert(self.service_label.clone(), String::new());
            if let Some(k) = &self.project_label {
                labels.insert(k.clone(), String::new());
            }
            labels.insert(l.service_label.clone(), mapping.value.clone());
            Some((l.until.timestamp_millis().checked_mul(1_000_000)?, labels))
        });
        (current, old)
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
#[derive(Deserialize, JsonSchema, Default)]
enum Period {
    #[serde(rename = "15m")]
    Minutes,
    #[serde(rename = "1h")]
    Hour,
    #[serde(rename = "6h")]
    Six,
    #[default]
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "7d")]
    Week,
}
impl Period {
    fn seconds(&self) -> i64 {
        match self {
            Self::Minutes => 900,
            Self::Hour => 3600,
            Self::Six => 21600,
            Self::Day => 86400,
            Self::Week => 604800,
        }
    }
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(in crate::ops) struct Cursor {
    pub(in crate::ops) since: String,
    pub(in crate::ops) before: String,
}
pub(in crate::ops) fn schema() -> Value {
    json!(schema_for!(Input))
}
fn ns(s: &str) -> Option<i64> {
    (s.len() == 19 && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
}
#[derive(Deserialize)]
struct Reply {
    status: String,
    data: Data,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Data {
    result_type: String,
    result: Vec<Stream>,
}
#[derive(Deserialize)]
struct Stream {
    stream: BTreeMap<String, String>,
    values: Vec<(String, String)>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
pub(in crate::ops) struct Entry {
    id: String,
    timestamp: String,
    message: String,
    level: String,
}
type Labels = BTreeMap<String, String>;
type Historical = (i64, Labels);

struct Query {
    endpoint: http::Endpoint,
    labels: Labels,
    old: Option<Historical>,
    search: String,
}
impl Query {
    async fn read(
        &self,
        labels: &Labels,
        start: i64,
        end: i64,
        limit: usize,
    ) -> Result<Vec<Entry>, Error> {
        let fields = labels
            .iter()
            .map(|(k, v)| format!("{k}={}", json!(v)))
            .collect::<Vec<_>>()
            .join(",");
        let mut query = format!("{{{fields}}}");
        if !self.search.is_empty() {
            query.push_str(&format!(" |= {}", json!(self.search)));
        }
        let mut url = self.endpoint.url("/loki/api/v1/query_range")?;
        url.query_pairs_mut()
            .append_pair("query", &query)
            .append_pair("start", &start.to_string())
            .append_pair("end", &end.to_string())
            .append_pair("direction", "backward")
            .append_pair("limit", &limit.to_string());
        let reply: Reply = self.endpoint.read_bounded(url, 2_000_000).await?;
        if reply.status != "success"
            || reply.data.result_type != "streams"
            || reply.data.result.len() > 100
        {
            return Err(http::failed());
        }
        let mut entries = vec![];
        let mut counts = HashMap::new();
        for stream in reply.data.result {
            let level = stream
                .stream
                .get("level")
                .or_else(|| stream.stream.get("severity"))
                .map(String::as_str)
                .unwrap_or("info");
            let mut tags = stream.stream.iter().collect::<Vec<_>>();
            tags.sort_by_cached_key(|(k, _)| {
                (
                    k.to_ascii_lowercase(),
                    k.bytes()
                        .map(|b| b.is_ascii_uppercase())
                        .collect::<Vec<_>>(),
                )
            });
            if entries.len() + stream.values.len() > limit {
                return Err(http::failed());
            }
            for (timestamp, message) in stream.values {
                if ns(&timestamp).is_none_or(|n| n < start || n >= end)
                    || message.encode_utf16().count() > 16384
                {
                    return Err(http::failed());
                }
                let digest = sha256(&serde_json::to_vec(&(&tags, &timestamp, &message))?);
                let n = counts.entry(digest.clone()).or_insert(0);
                entries.push(Entry {
                    id: format!("{digest}:{n}"),
                    timestamp,
                    message,
                    level: level.into(),
                });
                *n += 1;
            }
        }
        Ok(entries)
    }
    async fn combined(
        &self,
        start: i64,
        end: i64,
        limit: usize,
    ) -> Result<Vec<Entry>, Error> {
        let historical = async {
            if let Some((until, labels)) = &self.old
                && start < *until
            {
                self.read(labels, start, end.min(*until), limit).await
            } else {
                Ok(vec![])
            }
        };
        let (mut rows, old) =
            tokio::try_join!(self.read(&self.labels, start, end, limit), historical)?;
        rows.extend(old);
        rows.sort_by(|a, b| b.timestamp.cmp(&a.timestamp).then_with(|| a.id.cmp(&b.id)));
        rows.truncate(limit);
        Ok(rows)
    }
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
    let (mut inventory, _) = snapshot(&mut *pool.acquire().await?, &targets).await?;
    let app = inventory
        .as_mut()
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
    let (labels, old) = logs.selectors(app);
    let q = Query {
        endpoint,
        labels,
        old,
        search: input.search,
    };
    let now = Utc::now().timestamp_millis() * 1_000_000;
    let bad = || Error::bad("Log cursor is outside the allowed window.");
    let (start, end) = if let Some(c) = input.cursor {
        (
            ns(&c.since).ok_or_else(bad)?,
            ns(&c.before).ok_or_else(bad)?,
        )
    } else {
        (now - input.range.seconds() * 1_000_000_000, now)
    };
    if start < now - 169 * 3600 * 1_000_000_000
        || end > now + 60_000_000_000
        || end < start
        || end - start > 168 * 3600 * 1_000_000_000
    {
        return Err(bad());
    }
    let mut rows = q.combined(start, end, 201).await?;
    if rows.len() < 201 {
        return Ok(json!(crate::ops::responses::applications::LogPage {
            entries: rows,
            next_cursor: None
        }));
    }
    let boundary =
        ns(&rows.last().expect("201 entries").timestamp).ok_or_else(http::failed)?;
    rows.retain(|r| ns(&r.timestamp).is_some_and(|t| t > boundary));
    let next = if rows.is_empty() {
        rows = q.combined(boundary, boundary + 1, 1001).await?;
        if rows.len() > 1000 {
            return Err(Error::precondition(
                "More than 1,000 log entries share a timestamp. Refine the log source.",
            ));
        }
        boundary
    } else {
        boundary + 1
    };
    let cursor = (next > start).then(|| Cursor {
        since: start.to_string(),
        before: next.to_string(),
    });
    Ok(json!(crate::ops::responses::applications::LogPage {
        entries: rows,
        next_cursor: cursor
    }))
}
