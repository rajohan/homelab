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
    let chars: Vec<char> = content.trim().chars().collect();
    let mut passages = Vec::new();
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
            return passages;
        }
        start = end - OVERLAP;
    }
}

/// Replaces the passages of one memory with those of its current text. The embeddings
/// are filled in afterwards by `embed::index`.
pub(super) async fn store(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: Uuid,
    owner: &str,
    version: i32,
    title: &str,
    content: &str,
) -> Result<(), Error> {
    sqlx::query("DELETE FROM mira_memory_chunks WHERE memory_id=$1")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "INSERT INTO mira_memory_chunks (memory_id,ordinal,owner,version,title,content)
         SELECT $1,(place-1)::int,$2,$3,$4,passage
         FROM unnest($5::text[]) WITH ORDINALITY AS split(passage,place)",
    )
    .bind(id)
    .bind(owner)
    .bind(version)
    .bind(title)
    .bind(split(content))
    .execute(&mut **tx)
    .await?;
    Ok(())
}
