//! A manual turn can queue an exact job or PR through the same domain functions as the dashboard.
use super::*;
use crate::mira::{
    authority::RunPrincipal,
    code_job::{self, Content, Input},
};
use serde::de::DeserializeOwned;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Request<T> {
    pub id: Uuid,
    #[schemars(range(min = 0))]
    pub version: i32,
    #[serde(flatten)]
    pub detail: T,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Cloud {
    #[schemars(length(min = 1, max = 1000))]
    reason: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct File {
    id: Uuid,
    name: String,
}
#[derive(Deserialize, JsonSchema)]
struct Command {
    title: String,
    command: String,
    #[schemars(length(max = 4))]
    inputs: Vec<File>,
    #[schemars(length(max = 4))]
    outputs: Vec<String>,
    daytona: Cloud,
}
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Edits {
    edits_id: Uuid,
}
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Patch {
    #[serde(deserialize_with = "Option::deserialize")]
    patch_id: Option<Uuid>,
}
#[derive(Deserialize, JsonSchema)]
struct Paths {
    #[schemars(length(max = 20))]
    paths: Vec<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Fixed<T> {
    id: Uuid,
    #[schemars(range(min = 0))]
    version: i32,
    #[schemars(regex(pattern = r"^[a-f0-9]{40}$"))]
    commit: String,
    daytona: Option<Cloud>,
    #[serde(flatten)]
    selection: T,
}

pub(in crate::mira) const OPS: &[Operation] = &[
    Operation::operator::<Fixed<Edits>>(
        "mira_code_edit",
        "Check attached edits.json at its exact Homelab commit. Main is the default. Include daytona.reason only for a job needing cloud isolation.",
    ),
    Operation::operator::<Fixed<Patch>>(
        "mira_code_check",
        "Check the exact Homelab commit, optionally with an attached patch. Pass patchId:null for a clean checkout.",
    ),
    Operation::operator::<Fixed<Paths>>(
        "mira_code_read_sources",
        "Inspect selected tracked files at an exact Homelab commit. Pass an empty paths list to inspect the tree.",
    ),
    Operation::operator::<Request<Command>>(
        "mira_code_run",
        "Request an isolated Daytona command with a reason. Inputs must be attached to this chat. If the job awaits approval, direct the operator to the existing request.",
    ),
    Operation::operator::<Request<social::Submission>>(
        "mira_moltbook_publish",
        "Submit the text post or reply requested by the operator. Reuse its action UUID. Check mira_moltbook_submissions for the outcome; moderation may affect visibility.",
    ),
    Operation::operator::<Request<publication::ChatSite>>(
        "mira_herenow_publish",
        "Publish the requested files from this conversation to here.now. An update replaces the current files and requires the observed base version.",
    ),
    Operation::operator::<Request<code::Proposal>>(
        "mira_github_create_pr",
        "Queue the requested pull request from a successful structured-edit check in this conversation. For a new request use a stable UUID and version 0. Check mira_github_publications for delivery.",
    ),
];
pub(in crate::mira) fn handles(op: &str) -> bool {
    OPS.iter().any(|entry| entry.name == op)
}

async fn input_file(
    tx: &mut turns::Tx<'_>,
    run: &RunPrincipal,
    id: Uuid,
    name: String,
) -> Result<Input, Error> {
    let sha256 = sqlx::query_scalar("SELECT a.sha256 FROM mira_attachments a WHERE a.owner=$1 AND a.id=$2 AND a.ready_at IS NOT NULL AND a.deleted_at IS NULL AND a.bytes BETWEEN 1 AND 1048576
        AND EXISTS(SELECT FROM mira_messages m WHERE m.conversation_id=$3 AND m.attachment_ids @> jsonb_build_array(a.id::text)) FOR SHARE OF a")
        .bind(run.owner()).bind(id).bind(run.chat()).fetch_optional(&mut **tx).await?
        .ok_or_else(||Error::forbidden("Attach the selected input to this conversation before requesting the job."))?;
    Ok(Input { id, name, sha256 })
}

enum Selection {
    Edits(Uuid),
    Patch(Option<Uuid>),
    Sources(Vec<String>),
}
impl From<Patch> for Selection {
    fn from(p: Patch) -> Self {
        Self::Patch(p.patch_id)
    }
}
impl From<Edits> for Selection {
    fn from(p: Edits) -> Self {
        Self::Edits(p.edits_id)
    }
}
impl From<Paths> for Selection {
    fn from(p: Paths) -> Self {
        Self::Sources(p.paths)
    }
}

async fn fixed<T: DeserializeOwned + Into<Selection>>(
    tx: &mut turns::Tx<'_>,
    run: &RunPrincipal,
    value: &Value,
) -> Result<Request<Content>, Error> {
    let Fixed {
        id,
        version,
        commit,
        daytona,
        selection,
    } = Fixed::<T>::deserialize(value)?;
    use code_job::Check;
    let mut inputs = Vec::new();
    let (label, profile) = match selection.into() {
        Selection::Sources(paths) => ("Inspect", Check::Sources { id, commit, paths }),
        Selection::Edits(file) => {
            let input = input_file(tx, run, file, "edits.json".into()).await?;
            let profile = Check::Edits {
                id,
                commit,
                edits_sha256: input.sha256.clone(),
            };
            inputs.push(input);
            ("Edit and check", profile)
        }
        Selection::Patch(file) => {
            if let Some(file) = file {
                inputs.push(input_file(tx, run, file, "changes.txt".into()).await?);
            }
            (
                "Check",
                Check::Patch {
                    id,
                    commit,
                    patch_sha256: inputs.first().map(|i| i.sha256.clone()),
                },
            )
        }
    };
    profile.validate().map_err(Error::bad)?;
    Ok(Request {
        id,
        version,
        detail: Content {
            title: format!("{label} Homelab {}", &profile.commit()[..12]),
            command: format!("{}{}", code_job::CHECK_PREFIX, profile.arguments()),
            inputs,
            outputs: profile.outputs().iter().map(|s| s.to_string()).collect(),
            cloud_reason: daytona.map(|c| c.reason),
        },
    })
}
async fn command(
    tx: &mut turns::Tx<'_>,
    run: &RunPrincipal,
    value: &Value,
) -> Result<Request<Content>, Error> {
    let Request {
        id,
        version,
        detail: q,
    } = Request::<Command>::deserialize(value)?;
    if q.inputs.len() > 4 {
        return Err(Error::bad("Choose up to four input files."));
    }
    let mut inputs = Vec::new();
    for f in q.inputs {
        inputs.push(input_file(tx, run, f.id, f.name).await?);
    }
    Ok(Request {
        id,
        version,
        detail: Content {
            title: q.title,
            command: q.command,
            inputs,
            outputs: q.outputs,
            cloud_reason: Some(q.daytona.reason),
        },
    })
}
pub(in crate::mira) async fn apply(
    tx: &mut turns::Tx<'_>,
    run: &RunPrincipal,
    receipt: Uuid,
    task: Option<Uuid>,
    op: &str,
    value: &Value,
) -> Result<Value, Error> {
    if op == "mira_moltbook_publish" {
        return social::requested(tx, run, Request::deserialize(value)?).await;
    }
    if op == "mira_herenow_publish" {
        return publication::requested(tx, run, Request::deserialize(value)?).await;
    }
    if op == "mira_github_create_pr" {
        return code::requested(tx, run, Request::deserialize(value)?).await;
    }
    let job = match op {
        "mira_code_edit" => fixed::<Edits>(tx, run, value).await?,
        "mira_code_check" => fixed::<Patch>(tx, run, value).await?,
        "mira_code_read_sources" => fixed::<Paths>(tx, run, value).await?,
        "mira_code_run" => command(tx, run, value).await?,
        _ => return Err(Error::missing("Unknown code operation.")),
    };
    execution::requested(tx, run, receipt, task, job).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Draft<T> {
    pub version: i32,
    pub content_hash: String,
    pub content: T,
    state: String,
    message: Option<String>,
}
impl<T: DeserializeOwned> Draft<T> {
    /// Preserve terminal results, uncertain attempts and outstanding review decisions on retry.
    pub fn review(value: &mut Value) -> Result<Option<Self>, Error> {
        let draft = Self::deserialize(&*value)?;
        if draft.state != "draft" {
            return Ok(None);
        }
        if draft
            .message
            .as_deref()
            .is_some_and(|m| m.starts_with("Automatic review ("))
        {
            value["state"] = json!("awaiting_approval");
            value["approvalRequired"] = json!(true);
            return Ok(None);
        }
        Ok(Some(draft))
    }
}
