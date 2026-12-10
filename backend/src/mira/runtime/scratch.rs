//! What a run leaves in a provider's private directory: the copies of its attached
//! images, and for a provider that reads its instructions from a file, that file. Both
//! are removed when the run ends; a run the executor did not see to its end leaves them,
//! and every provider's cleanup sweeps them here once no run uses them.
use crate::Error;
use sqlx::PgPool;
use std::{fs::Metadata, path::Path, time::Duration};
use tokio::fs;
use uuid::Uuid;

/// How old a leftover must be before it is swept, so a run that is only starting keeps it.
const AGE: Duration = Duration::from_secs(24 * 3600);
/// The most leftovers one sweep removes.
const LIMIT: usize = 20;

/// Whether `meta` describes a link, which a sweep never follows or removes.
pub(in crate::mira) fn is_link(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

/// What a run leaves: a directory of image copies, or an instructions file.
enum Kind {
    Images,
    Instructions,
}

/// The run a leftover named `name` belongs to and what it is. Only names a run makes
/// match: the prefix, the run's id and the six characters the temporary name adds.
fn leftover(name: &str) -> Option<(Uuid, Kind)> {
    let (kind, rest) = if let Some(rest) = name.strip_prefix("mira-message-") {
        (Kind::Images, rest)
    } else {
        (Kind::Instructions, name.strip_prefix("mira-instructions-")?)
    };
    let (id, suffix) = rest.split_once('-')?;
    let run = Uuid::parse_str(id).ok()?;
    (run.simple().to_string() == id
        && suffix.len() == 6
        && suffix.bytes().all(|b| b.is_ascii_alphanumeric()))
    .then_some((run, kind))
}

fn io(_: std::io::Error) -> Error {
    Error::precondition("Mira could not clean up temporary run files.")
}

/// Remove a directory of image copies, but only one that holds nothing else.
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

/// Remove what runs that are no longer queued or running left in `home`.
pub(in crate::mira) async fn sweep(pool: &PgPool, home: &Path) -> Result<(), Error> {
    let mut entries = match fs::read_dir(home).await {
        Ok(entries) => entries,
        // A provider that has not run yet has made no directory.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(io(error)),
    };
    let mut removed = 0;
    while let Some(entry) = entries.next_entry().await.map_err(io)? {
        let Some((run, kind)) = entry.file_name().to_str().and_then(leftover) else {
            continue;
        };
        let meta = fs::symlink_metadata(entry.path()).await.map_err(io)?;
        let shape = match kind {
            Kind::Images => meta.is_dir(),
            Kind::Instructions => meta.is_file(),
        };
        if !shape
            || is_link(&meta)
            || meta.modified().map_err(io)?.elapsed().unwrap_or_default() < AGE
        {
            continue;
        }
        let active: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM mira_runs WHERE id=$1 AND state IN ('queued','running'))",
        )
        .bind(run)
        .fetch_one(pool)
        .await?;
        if active {
            continue;
        }
        let gone = match kind {
            Kind::Images => remove_images(&entry.path()).await?,
            Kind::Instructions => {
                fs::remove_file(entry.path()).await.map_err(io)?;
                true
            }
        };
        if gone {
            removed += 1;
            if removed >= LIMIT {
                break;
            }
        }
    }
    Ok(())
}
