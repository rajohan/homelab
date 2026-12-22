//! Embeddings of memory passages and of the request they are matched against.
use super::*;
use crate::ops::http;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

const API: &str = "https://api.openai.com/v1/embeddings";
const MODEL: &str = "text-embedding-3-small";
/// Length of one embedding from `MODEL`. The `embedding` column has the same length.
const DIMENSIONS: usize = 1536;
/// Passages embedded in one request.
const BATCH: i64 = 32;
/// Pause after a failed request, so an outage or a rejected key is not retried every pass.
const PAUSE: Duration = Duration::from_secs(300);

static RETRY: Mutex<Option<Instant>> = Mutex::new(None);

#[derive(Deserialize)]
struct Reply {
    data: Vec<Item>,
}
#[derive(Deserialize)]
struct Item {
    index: usize,
    embedding: Vec<f32>,
}

fn key() -> Option<String> {
    std::env::var("HOMELAB_MIRA_OPENAI_API_KEY")
        .ok()
        .filter(|key| !key.is_empty())
}

/// Embeds each input and returns the vectors as pgvector literals, in input order.
async fn request(
    key: &str,
    inputs: &[String],
    wait: Duration,
) -> Result<Vec<String>, Error> {
    let response = http::client()?
        .post(API)
        .bearer_auth(key)
        .timeout(wait)
        .json(&json!({"model": MODEL, "input": inputs, "encoding_format": "float"}))
        .send()
        .await
        .map_err(|_| http::failed())?;
    let reply: Reply =
        serde_json::from_slice(&http::body(response, 8 * 1024 * 1024).await?)
            .map_err(|_| http::failed())?;
    let mut vectors = vec![None; inputs.len()];
    for item in reply.data {
        let valid = item.embedding.len() == DIMENSIONS
            && item.embedding.iter().all(|value| value.is_finite());
        let Some(slot) = vectors
            .get_mut(item.index)
            .filter(|slot| valid && slot.is_none())
        else {
            return Err(http::failed());
        };
        let values: Vec<String> = item.embedding.iter().map(f32::to_string).collect();
        *slot = Some(format!("[{}]", values.join(",")));
    }
    vectors
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or_else(http::failed)
}

/// Embeds the request a search answers. Search continues by word alone when no key is
/// configured or the request fails.
///
/// @param text Request to embed.
/// @returns The vector as a pgvector literal, or `None`.
pub(super) async fn query(text: &str) -> Option<String> {
    let key = key()?;
    if text.trim().is_empty() || SECRET.is_match(text) {
        return None;
    }
    match request(&key, &[text.to_owned()], Duration::from_secs(4)).await {
        Ok(mut vectors) => vectors.pop(),
        Err(error) => {
            tracing::warn!(error = %error.1, "Memory search continues by word only");
            None
        }
    }
}

/// Brings the passage index up to date: splits memories whose passages are missing or
/// older than their text, then embeds a batch of passages that have no embedding yet.
///
/// @param pool Database to read from and write to.
pub(crate) async fn index(pool: &PgPool) -> Result<(), Error> {
    let stale = sqlx::query_scalar::<_, Uuid>(
        "SELECT m.id FROM mira_memory m WHERE m.deleted_at IS NULL AND NOT EXISTS(
             SELECT FROM mira_memory_chunks c WHERE c.memory_id=m.id AND c.version=m.version)
         ORDER BY m.id LIMIT 20",
    )
    .fetch_all(pool)
    .await?;
    for id in stale {
        let mut tx = pool.begin().await?;
        let row = sqlx::query_as::<_, (String, i32, String, String)>(
            "SELECT owner,version,title,content FROM mira_memory
             WHERE id=$1 AND deleted_at IS NULL FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some((owner, version, title, content)) = row {
            chunks::store(&mut tx, id, &owner, version, &title, &content).await?;
        }
        tx.commit().await?;
    }
    let Some(key) = key() else {
        return Ok(());
    };
    if RETRY
        .lock()
        .map_err(|_| http::failed())?
        .is_some_and(|at| Instant::now() < at)
    {
        return Ok(());
    }
    let pending = sqlx::query_as::<_, (Uuid, i32, String, String)>(
        "SELECT c.memory_id,c.ordinal,c.title,c.content FROM mira_memory_chunks c
         JOIN mira_memory m ON m.id=c.memory_id AND m.owner=c.owner AND m.version=c.version
         WHERE c.embedding IS NULL AND m.deleted_at IS NULL
           AND (m.knowledge->>'private') IS DISTINCT FROM 'true'
         ORDER BY c.memory_id,c.ordinal LIMIT $1",
    )
    .bind(BATCH)
    .fetch_all(pool)
    .await?;
    if pending.is_empty() {
        return Ok(());
    }
    let inputs: Vec<String> = pending
        .iter()
        .map(|(_, _, title, content)| format!("{title}\n\n{content}"))
        .collect();
    let vectors = match request(&key, &inputs, Duration::from_secs(30)).await {
        Ok(vectors) => vectors,
        Err(error) => {
            *RETRY.lock().map_err(|_| http::failed())? = Some(Instant::now() + PAUSE);
            return Err(error);
        }
    };
    for ((id, ordinal, title, content), vector) in pending.into_iter().zip(vectors) {
        // The text is compared again because the memory can change during the request.
        sqlx::query(
            "UPDATE mira_memory_chunks SET embedding=$5::text::vectors.halfvec,model=$6
             WHERE memory_id=$1 AND ordinal=$2 AND title=$3 AND content=$4
               AND EXISTS (SELECT FROM mira_memory m WHERE m.id=$1 AND m.deleted_at IS NULL
                    AND m.owner=mira_memory_chunks.owner AND m.version=mira_memory_chunks.version
                    AND (m.knowledge->>'private') IS DISTINCT FROM 'true')",
        )
        .bind(id)
        .bind(ordinal)
        .bind(title)
        .bind(content)
        .bind(vector)
        .bind(MODEL)
        .execute(pool)
        .await?;
    }
    Ok(())
}
