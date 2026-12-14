mod json_edit;
mod release;
pub(super) use release::valid_path;
pub(super) mod skill_plan;
use super::{turns::Tx, *};
use crate::ops::dependencies::{self, Item, numeric};
use serde::Serialize;
use sqlx::Row;
#[derive(Deserialize, Serialize, JsonSchema, Clone, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Pin {
    #[schemars(length(min = 1, max = 128))]
    dependency: String,
    #[schemars(regex(
        pattern = r"^[0-9]{1,9}\.[0-9]{1,9}\.[0-9]{1,9}(?:\.[0-9]{1,9}|-canary\.[0-9]{8}\.[0-9]{1,9})?$"
    ))]
    pinned: String,
    #[schemars(regex(
        pattern = r"^[0-9]{1,9}\.[0-9]{1,9}\.[0-9]{1,9}(?:\.[0-9]{1,9}|-canary\.[0-9]{8}\.[0-9]{1,9})?$"
    ))]
    available: String,
}
#[derive(Deserialize, Serialize, JsonSchema, Clone)]
struct Selected {
    #[serde(flatten)]
    pin: Pin,
    name: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SingleUpdate {
    #[serde(flatten)]
    pin: Pin,
    settings: Option<settings::Settings>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct All {
    #[schemars(length(min = 1))]
    all: Vec<Pin>,
    settings: Option<settings::Settings>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(untagged)]
enum Prepare {
    One(SingleUpdate),
    All(All),
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Accept {
    id: Uuid,
    #[schemars(range(min = 1))]
    version: i32,
    key: Uuid,
    request_id: Uuid,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Package {
    dependency: String,
    #[schemars(regex(
        pattern = r"^[0-9]{1,9}\.[0-9]{1,9}\.[0-9]{1,9}(?:\.[0-9]{1,9}|-canary\.[0-9]{8}\.[0-9]{1,9})?$"
    ))]
    version: String,
}
pub(super) fn output_schema(name: &str) -> Option<Value> {
    Some(match name {
        "mira_dependency_package" => dependencies::package_schema(),
        "mira_skill_update_plan" => skill_plan::output_schema(),
        _ => return None,
    })
}
pub(super) async fn package(input: Value) -> Result<Value, Error> {
    let p: Package = serde_json::from_value(input)?;
    dependencies::package(&p.dependency, &p.version).await
}

pub(super) const OPS: &[Operation] = &[
    Operation::operator::<skill_plan::Request>(
        "mira_skill_update_plan",
        "Prepare one edit plan for the exact skill versions reviewed in Updates. Supply the full Homelab commit and optionally the editsId for other dependencies in this conversation.",
    ),
    Operation::operator::<Package>(
        "mira_dependency_package",
        "Read the official archive URL and SHA-256 for windows:webview2 (NuGet SDK) or windows:browserRuntime (fixed x64 CAB), or npm package records and SHA-512 integrities for tooling:bun-lint. Supply the selected upstream version. For skills use mira_skill_update_plan.",
    ),
    Operation::operator::<Prepare>(
        "mira_source_prepare",
        "Create one task to prepare the selected confirmed upstream versions for review.",
    ),
    Operation::operator::<Record>(
        "mira_source_offer",
        "Show changed upstream versions for the same sources in your existing task.",
    ),
    Operation::operator::<Accept>(
        "mira_source_accept",
        "Approve the reviewed versions and continue the same task.",
    ),
];
fn changed() -> Error {
    Error::conflict(
        "The available dependency updates changed. Refresh and review the versions again.",
    )
}
fn repository() -> Option<String> {
    std::env::var("HOMELAB_DASHBOARD_RELEASE_REPOSITORY")
        .ok()
        .filter(|v| {
            let Some((owner, repo)) = v.split_once('/') else {
                return false;
            };
            [owner, repo].iter().all(|s| {
                !s.is_empty()
                    && s.len() <= 100
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
            })
        })
}
fn title(rows: &[Selected]) -> String {
    match rows {
        [one] => format!("Prepare {} {} for review", one.name, one.pin.available),
        _ => format!(
            "Prepare {} source dependency updates for review",
            rows.len()
        ),
    }
}
fn lines(rows: &[Selected]) -> String {
    rows.iter()
        .map(|r| {
            format!(
                "- {} ({}): {} to {}",
                r.name, r.pin.dependency, r.pin.pinned, r.pin.available
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}
fn key(owner: &str, repository: &str, rows: &[Selected]) -> Result<Uuid, Error> {
    let mut sorted: Vec<_> = rows.iter().collect();
    sorted.sort_by(|a, b| a.pin.dependency.cmp(&b.pin.dependency));
    let mut values = vec![owner, repository];
    for r in sorted {
        values.extend([r.pin.dependency.as_str(), &r.pin.pinned, &r.pin.available]);
    }
    let hash = turns::fingerprint(&values)?;
    Uuid::parse_str(&format!(
        "{}-{}-8{}-a{}-{}",
        &hash[..8],
        &hash[8..12],
        &hash[13..16],
        &hash[17..20],
        &hash[20..32]
    ))
    .map_err(|_| changed())
}
fn available(item: &Item) -> Option<Selected> {
    if item.status != "available" {
        return None;
    }
    Some(Selected {
        pin: Pin {
            dependency: item.id.clone(),
            pinned: item.pinned.clone(),
            available: item.available.clone()?,
        },
        name: item.name.clone(),
    })
}
async fn source_lock(tx: &mut Tx<'_>) -> Result<(), Error> {
    sqlx::query(
        "SELECT key FROM operation_snapshots WHERE key='homelab.dependencies' FOR SHARE",
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}
async fn prepare(
    pool: &PgPool,
    owner: &str,
    repository: &str,
    input: Prepare,
) -> Result<Value, Error> {
    let mut tx = pool.begin().await?;
    source_lock(&mut tx).await?;
    let current = dependencies::snapshot(&mut *tx)
        .await?
        .filter(|s| s.fresh)
        .ok_or_else(changed)?;
    let mut offered: Vec<_> = current.value.items.iter().filter_map(available).collect();
    let (expected, settings) = match input {
        Prepare::One(p) => (vec![p.pin], p.settings),
        Prepare::All(a) if a.all.len() == offered.len() => (a.all, a.settings),
        _ => return Err(changed()),
    };
    offered.retain(|v| expected.contains(&v.pin));
    if offered.is_empty() || offered.len() != expected.len() {
        return Err(changed());
    }
    offered.sort_by(|a, b| a.pin.dependency.cmp(&b.pin.dependency));
    let key = key(owner, repository, &offered)?;
    let mut description = format!(
        "In an isolated checkout of {repository}, prepare these source dependency updates together:\n{}\nOpen the Main workspace and use its returned commit as the base for all edits. Verify each upstream release and update its pins. For NuGet and WebView2 Runtime, use mira_dependency_package to obtain the exact archive URL and SHA-256. For the runtime, update config.windows.browserRuntime.version, url and sha256 in package.json. Capture non-skill edits with mira_code_workspace_snapshot. For bundled skills, pass the selected versions, the same commit and the snapshot editsId (when present) to mira_skill_update_plan. Check the combined edit plan with mira_code_edit on Main. After successful checks and cleanup, use mira_github_create_pr to open one pull request for the operator with a scoped title such as chore(deps): update source dependencies. Record its URL on the task. Leave merge, release and deployment to the operator.",
        lines(&offered)
    );
    if offered
        .iter()
        .any(|r| r.pin.dependency == "tooling:bun-lint")
    {
        description.push_str("\nFor Bun Canary (lint), use mira_dependency_package to obtain the reviewed wrapper and platform npm records. Set devDependencies.bun-lint-runtime to npm:bun@ followed by that exact version. Update the corresponding bun.lock records with those registry versions, platform metadata and SHA-512 integrities. The Main code check verifies the plan with a frozen, scriptless install and bun run check.");
    }
    crate::tasks::prepare_source(tx,owner,key,json!(offered),json!({"title":title(&offered),"description":description,"completionCriteria":"Record the open pull request URL, changed pins and verification results.","assignee":"mira","priority":"normal","status":"todo","autoStart":true,"labels":["dependencies"],"conversationId":null,"startSettings":settings,"dueAt":null})).await
}
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Offer {
    version: i32,
    number: i32,
    key: Uuid,
    previous: Vec<Selected>,
    next: Vec<Selected>,
}
async fn offer(
    tx: &mut Tx<'_>,
    owner: &str,
    id: Uuid,
    repository: &str,
) -> Result<Option<Offer>, Error> {
    let row=sqlx::query("SELECT preparation_key,preparation_updates,version,task_number,status,assignee FROM mira_tasks WHERE owner=$1 AND id=$2 AND deleted_at IS NULL").bind(owner).bind(id).fetch_optional(&mut **tx).await?.ok_or_else(||Error::missing("The linked task is no longer available."))?;
    let Some(previous_key) = row.get::<Option<Uuid>, _>("preparation_key") else {
        return Ok(None);
    };
    let Some(sqlx::types::Json(previous)) = row
        .try_get::<Option<sqlx::types::Json<Vec<Selected>>>, _>("preparation_updates")?
    else {
        return Ok(None);
    };
    if previous.is_empty()
        || row.get::<&str, _>("assignee") != "mira"
        || row.get::<&str, _>("status") == "done"
        || key(owner, repository, &previous)? != previous_key
    {
        return Ok(None);
    }
    let Some(source) = dependencies::snapshot(&mut **tx).await?.filter(|s| s.fresh)
    else {
        return Ok(None);
    };
    let mut next = vec![];
    for p in &previous {
        let Some(current) = source.value.items.iter().find(|r| r.id == p.pin.dependency)
        else {
            return Ok(None);
        };
        let Some(pinned) = current.version_key(&current.pinned) else {
            return Ok(None);
        };
        let Some(was) = current.version_key(&p.pin.available) else {
            return Ok(None);
        };
        if current.status == "current" && pinned >= was {
            continue;
        }
        let Some(new) = available(current) else {
            return Ok(None);
        };
        let Some(proposed) = current.version_key(&new.pin.available) else {
            return Ok(None);
        };
        if proposed <= pinned || proposed < was {
            return Ok(None);
        }
        next.push(new);
    }
    let key = key(owner, repository, &next)?;
    Ok((!next.is_empty() && key != previous_key).then(|| Offer {
        number: row.get("task_number"),
        version: row.get("version"),
        key,
        previous,
        next,
    }))
}
async fn accept(
    pool: &PgPool,
    owner: &str,
    repository: &str,
    q: Accept,
) -> Result<Value, Error> {
    if q.version < 1 || q.version == i32::MAX {
        return Err(Error::bad("Invalid task version."));
    }
    let mut tx = pool.begin().await?;
    crate::tasks::lock(&mut tx, owner, q.id).await?;
    let retry = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM mira_runs WHERE owner=$1 AND request_key=$2)",
    )
    .bind(owner)
    .bind(format!("{owner}:{}", q.request_id))
    .fetch_one(&mut *tx)
    .await?;
    if !retry {
        source_lock(&mut tx).await?;
        let offer = offer(&mut tx, owner, q.id, repository)
            .await?
            .filter(|offer| q.version == offer.version && q.key == offer.key)
            .ok_or_else(|| {
                Error::conflict(
                    "The task or available versions changed. Review the new selection.",
                )
            })?;
        crate::tasks::lock(&mut tx, owner, q.key).await?;
        if let Some(number)=sqlx::query_scalar::<_,i32>("SELECT task_number FROM mira_tasks WHERE owner=$1 AND id<>$2 AND preparation_key=$3 AND deleted_at IS NULL LIMIT 1").bind(owner).bind(q.id).bind(q.key).fetch_optional(&mut *tx).await?{
            return Err(Error::conflict(&format!("Task #{number} already has these exact versions. Continue in that task.")))
        }
        sqlx::query("SELECT id FROM mira_conversations WHERE owner=$1 AND id=(SELECT conversation_id FROM mira_tasks WHERE id=$2 AND owner=$1) FOR UPDATE").bind(owner).bind(q.id).execute(&mut *tx).await?;
        let (old_title,description)=sqlx::query_as::<_,(String,String)>("SELECT title,description FROM mira_tasks WHERE id=$1 AND owner=$2 AND version=$3 AND deleted_at IS NULL FOR UPDATE").bind(q.id).bind(owner).bind(q.version).fetch_optional(&mut *tx).await?.ok_or_else(changed)?;
        let before = lines(&offer.previous);
        let after = lines(&offer.next);
        let revised = if description.contains(&before) {
            description.replacen(&before, &after, 1)
        } else {
            format!("{description}\n\nApproved source updates:\n{after}")
        };
        if revised.encode_utf16().count() > 32_000 {
            return Err(Error::conflict(
                "Shorten the task description before adding the updated versions.",
            ));
        }
        let title = if old_title == title(&offer.previous) {
            title(&offer.next)
        } else {
            old_title
        };
        sqlx::query("UPDATE mira_tasks SET preparation_key=$3,preparation_updates=$4,title=$5,description=$6,status=CASE WHEN status='blocked' THEN 'todo' ELSE status END,version=version+1,updated_at=now() WHERE id=$1 AND owner=$2")
            .bind(q.id).bind(owner).bind(q.key).bind(json!(offer.next)).bind(title).bind(revised).execute(&mut *tx).await?;
        sqlx::query(
            "INSERT INTO mira_progress(id,task_id,actor,content) VALUES($1,$2,$3,$4)",
        )
        .bind(Uuid::now_v7())
        .bind(q.id)
        .bind(crate::actor(owner))
        .bind(format!("Approved updated source versions:\n{after}"))
        .execute(&mut *tx)
        .await?;
        crate::event(
            &mut tx,
            owner,
            "task.source_versions_approved",
            &q.id.to_string(),
        )
        .await?;
    }
    super::task_work::resume_source(tx, owner, q.id, q.version + 1, q.request_id, q.key)
        .await
}
pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let repo = repository();
    match op {
        "mira_source_prepare" => {
            prepare(
                pool,
                owner,
                repo.as_deref().ok_or_else(changed)?,
                serde_json::from_value(input)?,
            )
            .await
        }
        "mira_source_offer" => {
            let Record { id } = serde_json::from_value(input)?;
            let Some(repo) = repo else {
                return Ok(Value::Null);
            };
            let mut tx = pool.begin().await?;
            let view = offer(&mut tx, owner, id, &repo).await?;
            tx.commit().await?;
            Ok(json!(view))
        }
        "mira_source_accept" => {
            accept(
                pool,
                owner,
                repo.as_deref().ok_or_else(|| {
                    Error::conflict("The release repository is not configured.")
                })?,
                serde_json::from_value(input)?,
            )
            .await
        }
        _ => Err(Error::missing("Unknown source update action.")),
    }
}
