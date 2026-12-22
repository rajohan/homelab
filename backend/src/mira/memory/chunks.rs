//! Splits a memory into the passages that are indexed and embedded.
use super::*;

/// Longest passage, in characters. That is about 400 tokens of ordinary prose.
const SIZE: usize = 1600;
/// Characters a passage repeats from the one before it, so that a sentence cut at the
/// edge of one passage is whole in the next.
const OVERLAP: usize = 300;

/// Cuts text into overlapping passages, ending each at a line break or a space where
/// one falls in its last quarter. Empty text gives one empty passage, so that a memory
/// with only a title is still found.
fn split(content: &str) -> Vec<String> {
    // Anchor passages at paragraphs. An edit to one paragraph should not shift
    // every subsequent boundary, especially in long manuals. Group short lines
    // (lists and short paragraphs) so the index stays bounded.
    let mut parts = Vec::new();
    let mut start = 0;
    for (at, _) in content.match_indices("\n\n") {
        if at - start >= 480 {
            append(&content[start..at], &mut parts);
            start = at + 2;
        }
    }
    append(&content[start..], &mut parts);
    if parts.is_empty() {
        parts.push(String::new());
    }
    parts
}

fn append(content: &str, passages: &mut Vec<String>) {
    let chars: Vec<char> = content.trim().chars().collect();
    if chars.is_empty() {
        return;
    }
    let mut start = 0;
    loop {
        let mut end = (start + SIZE).min(chars.len());
        if end < chars.len() {
            let floor = start + SIZE * 3 / 4;
            let cut = (floor..end)
                .rev()
                .find(|&at| chars[at] == '\n')
                .or_else(|| (floor..end).rev().find(|&at| chars[at].is_whitespace()));
            if let Some(at) = cut {
                end = at + 1;
            }
        }
        let passage: String = chars[start..end].iter().collect();
        passages.push(passage.trim().to_owned());
        if end == chars.len() {
            return;
        }
        start = end - OVERLAP;
    }
}

/// Replaces the passages of one memory with those of its current text. The embeddings
/// are filled in afterwards by `embed::index`.
pub(in crate::mira) async fn store(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: Uuid,
    owner: &str,
    version: i32,
    title: &str,
    content: &str,
) -> Result<(), Error> {
    // A metadata-only edit must preserve even pre-upgrade passage boundaries.
    if version > 1
        && sqlx::query(
            "UPDATE mira_memory_chunks SET version=$3 WHERE memory_id=$1 AND owner=$2
         AND version=$3-1 AND EXISTS (
            SELECT FROM mira_memory_versions WHERE memory_id=$1 AND version=$3-1
            AND title=$4 AND content=$5)",
        )
        .bind(id)
        .bind(owner)
        .bind(version)
        .bind(title)
        .bind(content)
        .execute(&mut **tx)
        .await?
        .rows_affected()
            > 0
    {
        return Ok(());
    }
    // Read from the statement snapshot so even passages that move can reuse
    // a vector. Title and passage together are the embedding input.
    let parts = split(content);
    sqlx::query(
        "WITH prior AS MATERIALIZED (
             SELECT DISTINCT ON (content) content, model, embedding
             FROM mira_memory_chunks WHERE memory_id=$1 AND owner=$2 AND title=$4
                AND embedding IS NOT NULL
         )
         INSERT INTO mira_memory_chunks (memory_id,ordinal,owner,version,title,content,model,embedding)
         SELECT $1,(place-1)::int,$2,$3,$4,passage,p.model,p.embedding
         FROM unnest($5::text[]) WITH ORDINALITY AS split(passage,place)
         LEFT JOIN prior p ON p.content=split.passage
         ON CONFLICT (memory_id,ordinal) DO UPDATE SET
            version=excluded.version, title=excluded.title, content=excluded.content,
            model=excluded.model, embedding=excluded.embedding",
    )
    .bind(id)
    .bind(owner)
    .bind(version)
    .bind(title)
    .bind(&parts)
    .execute(&mut **tx)
    .await?;
    sqlx::query("DELETE FROM mira_memory_chunks WHERE memory_id=$1 AND ordinal >= $2")
        .bind(id)
        .bind(parts.len() as i32)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
