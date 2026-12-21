mod helper;
pub(crate) mod office;
pub(crate) mod picture;
pub(crate) mod preview;
pub(crate) mod recording;
pub(crate) mod resources;
mod retention;
pub(crate) mod thumbnail;
pub(crate) use retention::cleanup;

use crate::Error;
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Row, Transaction};
use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
};
use tokio::{
    fs,
    io::{AsyncReadExt, AsyncWriteExt},
};
use uuid::Uuid;

pub(crate) const LIMIT: usize = 25 * 1024 * 1024;
pub(crate) const MAX_PER_MESSAGE: usize = 8;
fn unavailable() -> Error {
    Error::precondition("The stored file could not be verified.")
}
fn io(_: std::io::Error) -> Error {
    Error::precondition("Mira file storage is unavailable.")
}
pub(crate) async fn directory() -> Result<PathBuf, Error> {
    let root = std::env::var_os("HOMELAB_MIRA_FILES_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| Error::precondition("Mira file storage is not configured."))?;
    let mut directories = fs::DirBuilder::new();
    directories.recursive(true);
    #[cfg(unix)]
    directories.mode(0o700);
    directories.create(&root).await.map_err(io)?;
    fs::canonicalize(root).await.map_err(io)
}
pub(crate) async fn lock(tx: &mut Transaction<'_, Postgres>) -> Result<(), Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('homelab:mira:files',0))")
        .execute(&mut **tx)
        .await?;
    Ok(())
}
async fn remove(path: &Path) -> Result<(), Error> {
    match fs::remove_file(path).await {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(io(e)),
    }
}
pub(crate) fn media(bytes: &[u8]) -> Result<&'static str, Error> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Ok("image/png");
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Ok("image/jpeg");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Ok("image/gif");
    }
    if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        return Ok("image/webp");
    }
    if bytes.starts_with(b"%PDF-") {
        return Ok("application/pdf");
    }
    if let Some(media) = recording::detect(bytes) {
        return Ok(media);
    }
    if let Ok(text) = std::str::from_utf8(bytes)
        && !text.bytes().any(|c| c < 32 && !matches!(c, 9 | 10 | 13))
    {
        return Ok("text/plain; charset=utf-8");
    }
    Err(Error::bad(
        "Use a supported image, document, audio, video or UTF-8 text file up to 25 MiB.",
    ))
}
/// Whether a stored file is an SVG drawing: UTF-8 text named `.svg`, which the viewer shows
/// as an image and the library draws a thumbnail of.
pub(crate) fn drawing(media_type: &str, name: &str) -> bool {
    media_type.starts_with("text/plain")
        && name
            .rsplit_once('.')
            .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("svg"))
}
#[derive(serde::Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Metadata {
    pub id: Uuid,
    pub name: String,
    pub media_type: String,
    pub bytes: i32,
    pub created_at: String,
}

/// Reserve before touching disk. A retry can finish a pending file left by an interrupted writer.
async fn reserve(
    pool: &PgPool,
    owner: &str,
    id: Uuid,
    name: &str,
    bytes: i32,
    hash: &str,
    kind: &str,
) -> Result<(), Error> {
    let mut tx = pool.begin().await?;
    lock(&mut tx).await?;
    let existing:Option<(bool,String,String)>=sqlx::query_as("SELECT owner=$2 AND deleted_at IS NULL,name,sha256 FROM mira_attachments WHERE id=$1")
        .bind(id).bind(owner).fetch_optional(&mut *tx).await?;
    if let Some((true, prior_name, prior_hash)) = &existing
        && prior_name == name
        && prior_hash == hash
    {
        tx.commit().await?;
        return Ok(());
    }
    if existing.is_some() {
        return Err(Error::conflict(
            "This upload identity was already used for another file.",
        ));
    }
    let fits:bool=sqlx::query_scalar("SELECT COALESCE(sum(bytes) FILTER(WHERE purged_at IS NULL),0)+$2::bigint<=53687091200 AND COALESCE(sum(bytes) FILTER(WHERE owner=$1 AND purged_at IS NULL),0)+$2::bigint<=10737418240 AND count(*) FILTER(WHERE owner=$1 AND created_at>now()-interval '1 minute')<20 AND count(*) FILTER(WHERE purged_at IS NULL)<25000 AND count(*) FILTER(WHERE owner=$1 AND purged_at IS NULL)<5000 FROM mira_attachments")
      .bind(owner).bind(i64::from(bytes)).fetch_one(&mut *tx).await?;
    if !fits {
        return Err(Error::precondition(
            "File storage or upload rate limit reached. Remove unused files or try again later.",
        ));
    }
    sqlx::query("INSERT INTO mira_attachments(id,owner,name,media_type,bytes,sha256) VALUES($1,$2,$3,$4,$5,$6)").bind(id).bind(owner).bind(name).bind(kind).bind(bytes).bind(hash).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

struct Reservation {
    id: Uuid,
    owner: String,
    name: String,
    hash: String,
    path: PathBuf,
}

pub(crate) struct Reservations<'p> {
    pool: &'p PgPool,
    files: Vec<Reservation>,
}

impl<'p> Reservations<'p> {
    pub(crate) fn new(pool: &'p PgPool) -> Self {
        Self {
            pool,
            files: Vec::new(),
        }
    }

    /// Reconcile after the caller's transaction has ended. A lost commit reply is uncertain.
    pub(crate) async fn finish<T>(self, result: Result<T, Error>) -> Result<T, Error> {
        if result.as_ref().is_err_and(|e| e.0.is_client_error()) && !self.files.is_empty()
        {
            let mut tx = self.pool.begin().await?;
            lock(&mut tx).await?;
            for file in &self.files {
                let pending: Option<Uuid> = sqlx::query_scalar(
                    "SELECT id FROM mira_attachments WHERE id=$1 AND owner=$2 AND name=$3 AND sha256=$4 AND ready_at IS NULL AND deleted_at IS NULL FOR UPDATE",
                ).bind(file.id).bind(&file.owner).bind(&file.name).bind(&file.hash).fetch_optional(&mut *tx).await?;
                if let Some(id) = pending {
                    remove(&file.path).await?;
                    sqlx::query("DELETE FROM mira_attachments WHERE id=$1")
                        .bind(id)
                        .execute(&mut *tx)
                        .await?;
                }
            }
            tx.commit().await?;
        }
        result
    }

    pub(crate) async fn prepare<'a>(
        &mut self,
        owner: &'a str,
        identity: FileIdentity,
        name: String,
        body: &'a [u8],
    ) -> Result<PendingFile<'a>, Error> {
        let file = PendingFile::prepare(self.pool, owner, identity, name, body).await?;
        self.files.push(Reservation {
            id: file.id,
            owner: owner.to_owned(),
            name: file.name.clone(),
            hash: file.hash.clone(),
            path: file.root.join(file.id.to_string()),
        });
        Ok(file)
    }
}

pub(crate) enum FileIdentity {
    GeneratedImage(Uuid),
    Upload(Uuid),
    Generated(Uuid),
}
pub(crate) struct PendingFile<'a> {
    owner: &'a str,
    body: &'a [u8],
    root: PathBuf,
    id: Uuid,
    name: String,
    kind: &'static str,
    hash: String,
}
impl<'a> PendingFile<'a> {
    async fn prepare(
        pool: &PgPool,
        owner: &'a str,
        identity: FileIdentity,
        name: String,
        body: &'a [u8],
    ) -> Result<Self, Error> {
        if body.is_empty()
            || body.len() > LIMIT
            || name.trim().is_empty()
            || name.encode_utf16().count() > 200
            || name
                .chars()
                .any(|c| c < ' ' || matches!(c, '\x7f' | '/' | '\\'))
        {
            return Err(Error::bad(
                "Use a filename without paths and a file between 1 byte and 25 MiB.",
            ));
        }
        let root = directory().await?;
        let kind = if office::candidate(body) {
            office::read(body).await?.media()
        } else {
            media(body)?
        };
        let hash = crate::ops::sha256(body);
        let id = match identity {
            FileIdentity::Upload(id) => id,
            FileIdentity::Generated(run) | FileIdentity::GeneratedImage(run) => {
                if matches!(identity, FileIdentity::GeneratedImage(_)) {
                    if !matches!(kind, "image/png" | "image/jpeg" | "image/webp") {
                        return Err(Error::bad("Unsupported generated image."));
                    }
                } else if body.len() > 1024 * 1024 || kind != "text/plain; charset=utf-8"
                {
                    return Err(Error::bad("Generate UTF-8 text files up to 1 MiB."));
                }
                let identity =
                    serde_json::to_vec(&("mira:generated-file:v1", run, &name, &hash))?;
                let hash = Sha256::digest(identity);
                let mut id = [0u8; 16];
                id.copy_from_slice(&hash[..16]);
                uuid::Builder::from_custom_bytes(id).into_uuid()
            }
        };
        let bytes = body.len() as i32;
        reserve(pool, owner, id, &name, bytes, &hash, kind).await?;
        Ok(Self {
            owner,
            body,
            root,
            id,
            name,
            kind,
            hash,
        })
    }
    pub(crate) async fn accept(
        self,
        tx: &mut Transaction<'_, Postgres>,
        actor: &str,
    ) -> Result<Metadata, Error> {
        let Self {
            owner,
            body,
            root,
            id,
            name,
            kind,
            hash,
        } = self;
        let bytes = body.len() as i32;
        lock(tx).await?;
        let record:Option<(bool,String)>=sqlx::query_as("SELECT ready_at IS NOT NULL,created_at::text FROM mira_attachments WHERE owner=$1 AND id=$2 AND sha256=$3 AND name=$4 AND deleted_at IS NULL FOR UPDATE").bind(owner).bind(id).bind(&hash).bind(&name).fetch_optional(&mut **tx).await?;
        let (ready, created_at) = record
            .ok_or_else(|| Error::conflict("This upload is no longer available."))?;
        if !ready {
            let path = root.join(id.to_string());
            remove(&path).await?;
            let mut options = fs::OpenOptions::new();
            options.create_new(true).write(true);
            #[cfg(unix)]
            options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
            let mut file = options.open(&path).await.map_err(io)?;
            file.write_all(body).await.map_err(io)?;
            file.sync_all().await.map_err(io)?;
            drop(file);
            #[cfg(unix)]
            fs::File::open(&root)
                .await
                .map_err(io)?
                .sync_all()
                .await
                .map_err(io)?;
            sqlx::query("UPDATE mira_attachments SET ready_at=now() WHERE id=$1")
                .bind(id)
                .execute(&mut **tx)
                .await?;
            crate::event_as(tx, owner, actor, "file.uploaded", &id.to_string()).await?;
        }
        Ok(Metadata {
            id,
            name,
            media_type: kind.into(),
            bytes,
            created_at,
        })
    }
}
pub(crate) async fn save(
    pool: &PgPool,
    owner: &str,
    actor: &str,
    id: Uuid,
    name: String,
    body: &[u8],
) -> Result<Metadata, Error> {
    let pending =
        PendingFile::prepare(pool, owner, FileIdentity::Upload(id), name, body).await?;
    let mut tx = pool.begin().await?;
    let file = pending.accept(&mut tx, actor).await?;
    tx.commit().await?;
    Ok(file)
}

pub(crate) async fn read(
    pool: &PgPool,
    owner: &str,
    id: Uuid,
) -> Result<(Metadata, Vec<u8>), Error> {
    let row=sqlx::query("SELECT name,media_type,bytes,created_at::text created_at,sha256 FROM mira_attachments WHERE owner=$1 AND id=$2 AND ready_at IS NOT NULL AND deleted_at IS NULL").bind(owner).bind(id).fetch_optional(pool).await?.ok_or_else(||Error::missing("File not found."))?;
    let bytes: i32 = row.get("bytes");
    let body = verified_bytes(id, bytes, row.get("sha256")).await?;
    Ok((
        Metadata {
            id,
            name: row.get("name"),
            bytes,
            media_type: row.get("media_type"),
            created_at: row.get("created_at"),
        },
        body,
    ))
}

/// Open a file of the store without following a link. `None` is anything but a regular file.
async fn open_plain(
    path: &Path,
) -> std::io::Result<Option<(fs::File, std::fs::Metadata)>> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    #[cfg(windows)]
    options.custom_flags(0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
    let file = options.open(path).await?;
    let metadata = file.metadata().await?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Ok(None);
        }
    }
    Ok(metadata.is_file().then_some((file, metadata)))
}

/// Read only the regular file named by an owned metadata snapshot and verify its contents.
pub(crate) async fn verified_bytes(
    id: Uuid,
    bytes: i32,
    sha256: &str,
) -> Result<Vec<u8>, Error> {
    if !(1..=LIMIT as i32).contains(&bytes) {
        return Err(unavailable());
    }
    let path = directory().await?.join(id.to_string());
    let (file, metadata) = open_plain(&path)
        .await
        .map_err(io)?
        .ok_or_else(unavailable)?;
    if metadata.len() != bytes as u64 {
        return Err(unavailable());
    }
    let mut body = Vec::with_capacity(bytes as usize);
    file.take(bytes as u64 + 1)
        .read_to_end(&mut body)
        .await
        .map_err(io)?;
    if body.len() != bytes as usize || crate::ops::sha256(&body) != sha256 {
        return Err(unavailable());
    }
    Ok(body)
}

/// Attach one file to its originating assistant reply. Retrying an existing
/// link is valid even when the reply has reached its limit.
pub(crate) async fn link_reply(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    chat: Uuid,
    run: Uuid,
    file: Uuid,
) -> Result<(), Error> {
    let linked = sqlx::query(
        "UPDATE mira_messages m SET attachment_ids=CASE
            WHEN m.attachment_ids @> $1 THEN m.attachment_ids ELSE m.attachment_ids||$1 END
        FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
        WHERE r.id=$2 AND r.owner=$3 AND c.id=$4 AND c.deleted_at IS NULL
          AND m.id=r.assistant_message_id AND m.conversation_id=c.id AND m.role='assistant'
          AND (jsonb_array_length(m.attachment_ids)<100 OR m.attachment_ids @> $1)",
    )
    .bind(serde_json::json!([file]))
    .bind(run)
    .bind(owner)
    .bind(chat)
    .execute(&mut **tx)
    .await?;
    if linked.rows_affected() != 1 {
        return Err(Error::conflict(
            "This response is unavailable or already contains 100 files.",
        ));
    }
    Ok(())
}

/// The most files one request deletes.
pub(crate) const DELETE_LIMIT: usize = 100;

/// Delete the owner's files together: either every file is deleted or, when one is missing
/// or still in use, none is. The stored bytes and thumbnails are removed after the commit.
pub(crate) async fn delete(
    pool: &PgPool,
    owner: &str,
    actor: &str,
    ids: &[Uuid],
) -> Result<(), Error> {
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() || ids.len() > DELETE_LIMIT {
        return Err(Error::bad("Delete between 1 and 100 files at a time."));
    }
    let root = directory().await?;
    let mut tx = pool.begin().await?;
    crate::mira::lock_controls(&mut tx, owner).await?;
    lock(&mut tx).await?;
    let found: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM mira_attachments WHERE id=ANY($1) AND owner=$2 FOR UPDATE",
    )
    .bind(&ids)
    .bind(owner)
    .fetch_all(&mut *tx)
    .await?;
    if found.len() != ids.len() {
        return Err(Error::missing(if ids.len() == 1 {
            "File not found."
        } else {
            "One of the files was not found. Refresh and try again."
        }));
    }
    let conflict:Option<(String,String)>=sqlx::query_as("SELECT a.name,c.reason FROM mira_attachments a CROSS JOIN LATERAL (SELECT CASE
        WHEN EXISTS(SELECT 1 FROM mira_improvements WHERE id=a.id AND owner=$2 AND state IN ('queued','checking','publishing','needs_attention')) THEN 'Finish or review automatic code work before deleting its edit file.'
        WHEN EXISTS(SELECT 1 FROM mira_code_publications WHERE owner=$2 AND state IN ('queued','publishing') AND content->'edits'->>'id'=a.id::text) THEN 'Cancel or finish code publication before deleting its tested input.'
        WHEN EXISTS(SELECT 1 FROM mira_code_jobs WHERE owner=$2 AND (state IN ('queued','running') OR cleanup='pending') AND content->'inputs' @> jsonb_build_array(jsonb_build_object('id',a.id::text))) THEN 'Cancel or finish the code job before deleting its input file.'
        WHEN EXISTS(SELECT 1 FROM mira_runs r JOIN mira_messages m ON m.conversation_id=r.conversation_id WHERE r.owner=$2 AND r.state IN ('queued','running') AND m.attachment_ids @> jsonb_build_array(a.id::text)) THEN 'Stop or finish the queued or running conversation before deleting this file.'
        WHEN EXISTS(SELECT FROM mira_chat_inputs i JOIN mira_messages m ON m.id=i.id
            WHERE i.owner=$2 AND i.state IN ('pending','sending') AND m.attachment_ids @> jsonb_build_array(a.id::text))
          OR EXISTS(SELECT FROM mira_addressees q JOIN mira_messages m ON m.id=q.message_id
            WHERE q.owner=$2 AND q.state='pending' AND m.attachment_ids @> jsonb_build_array(a.id::text))
        THEN 'This file is still needed by a queued message. Wait for the conversation to finish.' END AS reason) c
        WHERE a.id=ANY($1) AND c.reason IS NOT NULL ORDER BY a.name,a.id LIMIT 1")
        .bind(&ids).bind(owner).fetch_optional(&mut *tx).await?;
    if let Some((name, reason)) = conflict {
        return Err(Error::conflict(&if ids.len() == 1 {
            reason
        } else {
            format!("{name}: {reason} No file was deleted.")
        }));
    }
    let deleted: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE mira_attachments SET deleted_at=now(),name='Deleted file'
         WHERE id=ANY($1) AND owner=$2 AND deleted_at IS NULL RETURNING id",
    )
    .bind(&ids)
    .bind(owner)
    .fetch_all(&mut *tx)
    .await?;
    for id in deleted {
        crate::event_as(&mut tx, owner, actor, "file.deleted", &id.to_string()).await?;
    }
    tx.commit().await?;
    // A file left on disk keeps its row unpurged, and retention cleanup removes it later.
    let mut purged = Vec::with_capacity(ids.len());
    for id in ids {
        if remove(&thumbnail::path(&root, id)).await.is_ok()
            && remove(&root.join(id.to_string())).await.is_ok()
        {
            purged.push(id);
        }
    }
    sqlx::query("UPDATE mira_attachments SET purged_at=now(),sha256='' WHERE id=ANY($1) AND owner=$2 AND deleted_at IS NOT NULL AND purged_at IS NULL").bind(&purged).bind(owner).execute(pool).await?;
    if purged.len() != found.len() {
        return Err(Error::precondition("Mira file storage is unavailable."));
    }
    Ok(())
}
