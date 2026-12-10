use super::turns::{self, Turn, Tx};
use super::*;
use serde::Serialize;

pub(super) const OPS: &[Operation] = &[
    Operation::new::<History>(
        "mira_task_work_history",
        "Read the run history for an owned task.",
        "mira:runs:read",
    ),
    Operation::operator::<Start>(
        "mira_task_work_start",
        "Start or continue work on a versioned task assigned to Mira.",
    ),
];
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct History {
    id: Uuid,
    before: Option<Uuid>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Start {
    id: Uuid,
    #[schemars(range(min = 1))]
    version: i32,
    request_id: Uuid,
    #[serde(default)]
    #[schemars(length(max = 4000))]
    instructions: String,
    // Keep historical request fingerprints stable across upgrades.
    #[schemars(skip)]
    reviewed_run_id: Option<Uuid>,
}

async fn lock(tx: &mut Tx<'_>, owner: &str, task: Uuid) -> Result<(), Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("mira:task:{owner}:{task}"))
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(super) async fn resume_source(
    tx: Tx<'_>,
    owner: &str,
    id: Uuid,
    version: i32,
    request_id: Uuid,
    selection: Uuid,
) -> Result<Value, Error> {
    let input=Start{id,version,request_id,instructions:"Continue with the updated source versions I approved in the task description.".into(),reviewed_run_id:None};
    start(tx, owner, input, Some(selection)).await
}

async fn start(
    mut tx: Tx<'_>,
    owner: &str,
    mut q: Start,
    selection: Option<Uuid>,
) -> Result<Value, Error> {
    q.instructions = bounded(&q.instructions, 0, 4000)?.to_owned();
    let hash = if let Some(key) = selection {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Approved<'a> {
            id: Uuid,
            version: i32,
            request_id: Uuid,
            reviewed_run_id: Option<Uuid>,
            instructions: &'a str,
        }
        turns::fingerprint(&(
            Approved {
                id: q.id,
                version: q.version,
                request_id: q.request_id,
                reviewed_run_id: q.reviewed_run_id,
                instructions: &q.instructions,
            },
            key,
        ))?
    } else {
        turns::fingerprint(&q)?
    };
    lock(&mut tx, owner, q.id).await?;
    let existing=sqlx::query_as::<_,(Uuid,Option<Uuid>,Uuid,String)>("SELECT id,task_id,conversation_id,request_hash FROM mira_runs WHERE owner=$1 AND request_key=$2")
        .bind(owner).bind(format!("{owner}:{}",q.request_id)).fetch_optional(&mut *tx).await?;
    if let Some((id, task, chat, stored)) = existing {
        if task != Some(q.id) || stored != hash {
            return Err(Error::conflict(
                "This request belongs to a different task action.",
            ));
        }
        tx.commit().await?;
        return Ok(json!(output::StartedRun {
            id,
            conversation_id: chat
        }));
    }
    let link=sqlx::query_scalar::<_,Option<Uuid>>("SELECT conversation_id FROM mira_tasks WHERE id=$1 AND owner=$2 AND deleted_at IS NULL")
        .bind(q.id).bind(owner).fetch_optional(&mut *tx).await?.ok_or_else(||Error::missing("Task not found."))?;
    if let Some(chat) = link {
        let owned=sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_conversations WHERE id=$1 AND owner=$2 AND archived_at IS NULL AND deleted_at IS NULL FOR UPDATE")
            .bind(chat).bind(owner).fetch_optional(&mut *tx).await?;
        if owned.is_none() {
            return Err(Error::conflict(
                "Restore the task's archived conversation before continuing.",
            ));
        }
    }
    let (number,version,chat,assignee,state)=sqlx::query_as::<_,(i32,i32,Option<Uuid>,String,String)>("SELECT task_number,version,conversation_id,assignee,status FROM mira_tasks WHERE id=$1 AND owner=$2 AND deleted_at IS NULL FOR UPDATE")
        .bind(q.id).bind(owner).fetch_optional(&mut *tx).await?.ok_or_else(||Error::missing("Task not found."))?;
    if version != q.version || chat != link {
        return Err(Error::conflict(
            "The task changed. Refresh before starting work.",
        ));
    }
    if assignee != "mira" || matches!(state.as_str(), "done" | "blocked") {
        return Err(Error::precondition(
            "Assign an unfinished, unblocked task to Mira before starting work.",
        ));
    }
    if let Some(chat) = link {
        let pending=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM mira_chat_inputs WHERE owner=$1 AND conversation_id=$2 AND state IN ('pending','sending'))")
            .bind(owner).bind(chat).fetch_one(&mut *tx).await?;
        if pending {
            return Err(Error::conflict("An earlier chat message is still pending."));
        }
    }
    let chat = link.unwrap_or_else(Uuid::now_v7);
    if link.is_none() {
        sqlx::query("INSERT INTO mira_conversations(id,owner,title) VALUES($1,$2,$3)")
            .bind(chat)
            .bind(owner)
            .bind(format!("Task #{number}"))
            .execute(&mut *tx)
            .await?;
    }
    let mut text = format!(
        "Task #{number}\n\nRead the saved task with tasks_read before working. Follow its current title, description and completion criteria."
    );
    if !q.instructions.is_empty() {
        text.push_str("\n\nAdditional instructions:\n");
        text.push_str(&q.instructions);
    }
    if selection.is_some() {
        text.push_str("\nInspect the retained Git changes against the updated dependency list. Keep compatible edits and reconcile superseded pins, URLs and hashes. Capture and check the revised plan before proposing publication. If an edit conflicts with the approved versions and its intent is unclear, preserve it and report the conflict on the task.");
    }
    let actor = crate::actor(owner);
    let id = turns::enqueue(
        &mut tx,
        owner,
        &actor,
        Turn {
            chat,
            request: q.request_id,
            text: &text,
            hash: &hash,
            files: &[],
            device: None,
            manual: true,
            task: Some(q.id),
            existing_message: None,
            to: turns::To::Mentions,
            ceiling: None,
        },
    )
    .await?;
    sqlx::query("UPDATE mira_tasks SET conversation_id=$3,version=version+1,updated_at=now() WHERE id=$1 AND owner=$2")
        .bind(q.id).bind(owner).bind(chat).execute(&mut *tx).await?;
    let note = if link.is_some() {
        "Requested continued work in the linked conversation."
    } else {
        "Requested Mira to start work in a linked conversation."
    };
    sqlx::query(
        "INSERT INTO mira_progress(id,task_id,actor,content) VALUES($1,$2,$3,$4)",
    )
    .bind(Uuid::now_v7())
    .bind(q.id)
    .bind(&actor)
    .bind(note)
    .execute(&mut *tx)
    .await?;
    crate::event(&mut tx, owner, "task.run_requested", &q.id.to_string()).await?;
    tx.commit().await?;
    Ok(json!(output::StartedRun {
        id,
        conversation_id: chat
    }))
}

pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    match op {
        "mira_task_work_start" => {
            start(
                pool.begin().await?,
                owner,
                serde_json::from_value(input)?,
                None,
            )
            .await
        }
        "mira_task_work_history" => {
            let q: History = serde_json::from_value(input)?;
            let mut tx = pool.begin().await?;
            sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
                .execute(&mut *tx)
                .await?;
            let (version,chat)=sqlx::query_as::<_,(i32,Option<Uuid>)>("SELECT version,conversation_id FROM mira_tasks WHERE id=$1 AND owner=$2 AND deleted_at IS NULL")
                .bind(q.id).bind(owner).fetch_optional(&mut *tx).await?.ok_or_else(||Error::missing("Task not found."))?;
            let runs = super::runs::task_page(&mut tx, owner, q.id, q.before).await?;
            tx.commit().await?;
            Ok(json!(super::runs::TaskHistory {
                runs,
                version,
                conversation_id: chat
            }))
        }
        _ => Err(Error::missing("Unknown task work operation.")),
    }
}
