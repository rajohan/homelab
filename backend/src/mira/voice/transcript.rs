use super::*;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Messages {
    conversation_id: Uuid,
    #[schemars(length(min = 1, max = 32))]
    lines: Vec<Line>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Speaker {
    Caller,
    Mira,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Line {
    id: Uuid,
    speaker: Speaker,
    #[schemars(length(min = 1, max = 32000))]
    text: String,
}

// Both callers hold the chat lock. Whichever arrives first, a background
// request and its caption share one immutable message and one place in history.
pub(in crate::mira) async fn record(
    tx: &mut turns::Tx<'_>,
    chat: Uuid,
    speech: Uuid,
    role: &str,
    text: &str,
) -> Result<(Uuid, bool), Error> {
    let text = text.trim();
    if text.is_empty() || text.contains('\0') || text.chars().count() > 32000 {
        return Err(Error::bad("Invalid spoken message."));
    }
    let id = Uuid::now_v7();
    let added = sqlx::query(
        "INSERT INTO mira_messages(id,conversation_id,role,content,state,speech_id)
         VALUES ($1,$2,$3,$4,'completed',$5)
         ON CONFLICT (conversation_id,speech_id) WHERE speech_id IS NOT NULL DO NOTHING",
    )
    .bind(id)
    .bind(chat)
    .bind(role)
    .bind(text)
    .bind(speech)
    .execute(&mut **tx)
    .await?;
    if added.rows_affected() == 1 {
        return Ok((id, true));
    }
    let existing = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM mira_messages WHERE conversation_id=$1 AND speech_id=$2
              AND role=$3 AND content=$4 AND state='completed'",
    )
    .bind(chat)
    .bind(speech)
    .bind(role)
    .bind(text)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| {
        Error::conflict("This spoken message was already saved with different content.")
    })?;
    Ok((existing, false))
}

// Saving speech alone never queues a run, marks anything read or issues an approval.
pub(super) async fn save(
    pool: &PgPool,
    owner: &str,
    input: Messages,
) -> Result<Value, Error> {
    if input.lines.is_empty()
        || input.lines.len() > 32
        || input
            .lines
            .iter()
            .map(|line| line.text.len())
            .sum::<usize>()
            > 256000
    {
        return Err(Error::bad("Invalid spoken message batch."));
    }
    let chat = input.conversation_id;
    let mut tx = pool.begin().await?;
    sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM mira_conversations WHERE owner=$1 AND id=$2 AND parent_run_id IS NULL
         AND deleted_at IS NULL AND archived_at IS NULL FOR UPDATE",
    )
    .bind(owner)
    .bind(chat)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| Error::missing("The original chat is no longer active."))?;
    let mut changed = false;
    for line in input.lines {
        let role = match line.speaker {
            Speaker::Caller => "user",
            Speaker::Mira => "assistant",
        };
        let (_, added) = record(&mut tx, chat, line.id, role, &line.text).await?;
        changed |= added;
    }
    if changed {
        sqlx::query(
            "UPDATE mira_conversations SET updated_at=clock_timestamp() WHERE id=$1",
        )
        .bind(chat)
        .execute(&mut *tx)
        .await?;
        crate::event(&mut tx, owner, "call.transcribed", &chat.to_string()).await?;
    }
    tx.commit().await?;
    Ok(json!(Record { id: chat }))
}
