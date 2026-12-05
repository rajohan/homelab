use super::{Runtime, config::is_link};
use crate::Error;
use sqlx::PgPool;
use std::{path::Path, time::Duration};
use tokio::fs;
use uuid::Uuid;

fn run_directory(name: &str) -> Option<Uuid> {
    let (id, suffix) = name.strip_prefix("mira-message-")?.split_once('-')?;
    let run = Uuid::parse_str(id).ok()?;
    (run.simple().to_string() == id
        && suffix.len() == 6
        && suffix.bytes().all(|b| b.is_ascii_alphanumeric()))
    .then_some(run)
}

fn io(_: std::io::Error) -> Error {
    Error::precondition("Mira could not clean up temporary chat images.")
}

async fn remove_images(path: &Path) -> Result<bool, Error> {
    let mut entries = fs::read_dir(path).await.map_err(io)?;
    let mut files = vec![];
    while let Some(entry) = entries.next_entry().await.map_err(io)? {
        let meta = fs::symlink_metadata(entry.path()).await.map_err(io)?;
        let name = entry.file_name();
        if !meta.is_file()
            || is_link(&meta)
            || !name
                .to_str()
                .is_some_and(|id| Uuid::parse_str(id).is_ok_and(|u| u.to_string() == id))
        {
            return Ok(false);
        }
        files.push(entry.path());
    }
    for file in files {
        fs::remove_file(file).await.map_err(io)?;
    }
    fs::remove_dir(path).await.map_err(io)?;
    Ok(true)
}

impl Runtime {
    pub(in crate::mira) async fn cleanup_scratch(
        &self,
        pool: &PgPool,
    ) -> Result<(), Error> {
        let mut entries = fs::read_dir(&self.config.codex_home).await.map_err(io)?;
        let mut removed = 0;
        while let Some(entry) = entries.next_entry().await.map_err(io)? {
            let Some(run) = entry.file_name().to_str().and_then(run_directory) else {
                continue;
            };
            let meta = fs::symlink_metadata(entry.path()).await.map_err(io)?;
            if !meta.is_dir()
                || is_link(&meta)
                || meta.modified().map_err(io)?.elapsed().unwrap_or_default()
                    < Duration::from_secs(24 * 3600)
            {
                continue;
            }
            let active:bool = sqlx::query_scalar("SELECT EXISTS(SELECT FROM mira_runs WHERE id=$1 AND state IN ('queued','running'))")
                .bind(run).fetch_one(pool).await?;
            if !active && remove_images(&entry.path()).await? {
                removed += 1;
                if removed >= 20 {
                    break;
                }
            }
        }
        Ok(())
    }
}
