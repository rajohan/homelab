//! Derive repository labels from the checked change. Never copy arbitrary
//! strings (including automation triggers) from issues or earlier PRs.
use super::*;
use std::collections::BTreeSet;

#[derive(Deserialize)]
pub(super) struct Label {
    name: String,
}

#[derive(Deserialize)]
struct Example {
    title: String,
    labels: Vec<Label>,
}

#[derive(Deserialize)]
pub(super) struct LabeledPull {
    #[serde(flatten)]
    pub record: pulls::PullRecord,
    pub labels: Vec<Label>,
}

type Selection = BTreeSet<&'static str>;

fn subject(title: &str) -> Option<(&str, &str)> {
    let (kind, rest) = title.split_once('(')?;
    Some((kind, rest.split_once(')')?.0))
}

fn select(title: &str, files: &[Value], recent: &[Example]) -> Result<Selection, Error> {
    let (kind, scope) = subject(title).ok_or_else(invalid)?;
    let category = match (kind, scope) {
        ("chore" | "build", "deps" | "deps-dev" | "dependencies") => "type: dependencies",
        ("docs", _) => "type: documentation",
        ("feat", _) => "type: feature",
        ("fix" | "revert", _) => "type: bugfix",
        ("refactor", _) => "type: refactor",
        ("test", _) => "type: tests",
        ("perf", _) => "type: performance",
        _ => "type: maintenance",
    };
    let mut chosen =
        Selection::from([category, "status: needs-review", "priority: medium"]);
    let area = match scope {
        "mira" | "chat" | "agents" => Some("area: chat"),
        "identity" | "auth" => Some("area: auth"),
        "settings" => Some("area: settings"),
        "ops" | "hosts" | "monitoring" | "updates" | "backup" => Some("area: ops"),
        "database" | "db" => Some("area: database"),
        "tasks" => Some("area: tasks"),
        "files" => Some("area: files"),
        "notifications" => Some("area: notifications"),
        "ci" => Some("area: ci"),
        "docker" => Some("area: docker"),
        _ => None,
    };
    chosen.extend(area);
    for file in files {
        let path = file["path"].as_str().ok_or_else(invalid)?;
        if path.starts_with(".github/") {
            chosen.insert("area: ci");
        }
        if path.starts_with("backend/") || path == "Cargo.lock" || path == "Cargo.toml" {
            chosen.insert("area: backend");
        }
        if path.starts_with("apps/")
            || path.starts_with("packages/ui/")
            || path.starts_with("backend/windows/")
        {
            chosen.insert("area: frontend");
        }
        if path.starts_with("apps/auth/") || path.starts_with("backend/auth/") {
            chosen.insert("area: auth");
        }
        if path.starts_with("backend/host/") || path.starts_with("deploy/") {
            chosen.insert("area: ops");
        }
        if path.starts_with("backend/sql/") || path.starts_with("backend/database/") {
            chosen.insert("area: database");
        }
        if path.ends_with("Dockerfile") || path.contains("compose.") {
            chosen.insert("area: docker");
        }
        if path.contains("/mira/") {
            chosen.insert("area: chat");
        }
    }
    // For unrecognized scopes, use an existing, same-scope area before the
    // generic fallback. Never infer urgency or a deployment from another PR.
    if area.is_none() {
        let same = recent
            .iter()
            .filter(|p| subject(&p.title).is_some_and(|(_, s)| s == scope));
        let areas = [
            "area: settings",
            "area: tasks",
            "area: notifications",
            "area: files",
            "area: auth",
            "area: sessions",
            "area: database",
            "area: chat",
            "area: ci",
            "area: ops",
            "area: docker",
            "area: frontend",
            "area: backend",
        ];
        if let Some(name) = same
            .flat_map(|p| &p.labels)
            .find_map(|label| areas.iter().copied().find(|s| *s == label.name))
        {
            chosen.insert(name);
        }
    }
    if !chosen.iter().any(|s| s.starts_with("area: ")) {
        chosen.insert("area: ops");
    }
    Ok(chosen)
}

pub(super) fn contains(actual: &[Label], wanted: &Selection) -> bool {
    wanted
        .iter()
        .all(|name| actual.iter().any(|l| l.name == *name))
}

impl Reader<'_> {
    pub(super) async fn publication_labels(
        &self,
        title: &str,
        files: &[Value],
    ) -> Result<Selection, Error> {
        let catalog: Vec<Label> =
            self.repository("/labels?per_page=100", 1 << 20).await?;
        let recent: Vec<Example> = self
            .repository(
                "/pulls?state=all&sort=created&direction=desc&per_page=30",
                4 << 20,
            )
            .await?;
        let selected = select(title, files, &recent)?;
        if !contains(&catalog, &selected) {
            return Err(Error::precondition(
                "Check the repository label catalog before publication.",
            ));
        }
        Ok(selected)
    }
}
