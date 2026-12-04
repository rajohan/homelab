use crate::{
    Error,
    attachments::{self, FileIdentity, PendingFile, Reservations},
    mira::{authority::RunPrincipal, files},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;
use sqlx::PgPool;
use std::{collections::HashSet, path::Path};

pub(super) fn configured() -> bool {
    std::env::var_os("HOMELAB_MIRA_FILES_DIR")
        .is_some_and(|s| Path::new(&s).is_absolute())
}

pub(super) fn frame(value: &Value) -> bool {
    value.get("id").is_none()
        && value["method"] == "item/completed"
        && value["params"]["item"]["type"] == "imageGeneration"
}

fn invalid() -> Error {
    Error::precondition("Codex returned an invalid generated image.")
}

async fn image_bytes(home: &Path, item: &Value) -> Result<Vec<u8>, Error> {
    if let Some(encoded) = item["result"].as_str().filter(|s| !s.is_empty()) {
        if encoded.len() > attachments::LIMIT.div_ceil(3) * 4 {
            return Err(invalid());
        }
        return STANDARD.decode(encoded).map_err(|_| invalid());
    }
    let file = Path::new(
        item["savedPath"]
            .as_str()
            .filter(|s| s.len() <= 4096)
            .ok_or_else(invalid)?,
    )
    .to_owned();
    let root = home.join("generated_images");
    tokio::task::spawn_blocking(move || {
        if !file.is_absolute()
            || !file.starts_with(&root)
            || file == root
            || root.canonicalize().map_err(|_| invalid())? != root
            || file.canonicalize().map_err(|_| invalid())? != file
        {
            return Err(invalid());
        }
        super::read_regular(&file, attachments::LIMIT as u64)
    })
    .await
    .map_err(|_| invalid())?
}

pub(super) async fn save(
    pool: &PgPool,
    run: &RunPrincipal,
    home: &Path,
    turn: &str,
    item: &Value,
    delivered: &mut HashSet<String>,
) -> Result<(), Error> {
    if item["status"] != "completed" || !item["failure"].is_null() {
        return Ok(());
    }
    let id = item["id"]
        .as_str()
        .filter(|s| !s.is_empty() && s.encode_utf16().count() <= 200)
        .ok_or_else(invalid)?;
    if delivered.contains(id) {
        return Ok(());
    }
    if delivered.len() >= 8 {
        return Err(Error::precondition(
            "At most eight images can be saved per turn.",
        ));
    }
    let bytes = image_bytes(home, item).await?;
    let ext = match attachments::media(&bytes)? {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        _ => return Err(invalid()),
    };
    let dimensions = imagesize::blob_size(&bytes).map_err(|_| invalid())?;
    if bytes.len() > attachments::LIMIT
        || dimensions.width == 0
        || dimensions.height == 0
        || dimensions.width.saturating_mul(dimensions.height) > 40_000_000
    {
        return Err(invalid());
    }
    let name = format!(
        "generated-{}.{ext}",
        &crate::ops::sha256(id.as_bytes())[..16]
    );
    let mut reservations = Reservations::new(pool);
    let pending = reservations
        .prepare(
            run.owner(),
            FileIdentity::GeneratedImage(run.id()),
            name,
            &bytes,
        )
        .await?;
    let result = attach(pool, run, turn, pending).await;
    reservations.finish(result).await?;
    delivered.insert(id.to_owned());
    Ok(())
}

async fn attach(
    pool: &PgPool,
    run: &RunPrincipal,
    turn: &str,
    pending: PendingFile<'_>,
) -> Result<(), Error> {
    let mut tx = pool.begin().await?;
    let live = sqlx::query_scalar::<_,uuid::Uuid>("SELECT r.id FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
        WHERE r.id=$1 AND r.lease_token=$2 AND r.owner=$3 AND c.id=$4 AND r.provider_turn=$5 AND c.deleted_at IS NULL AND c.archived_at IS NULL
        AND r.state='running' AND NOT r.cancel_requested AND r.lease_expires_at>clock_timestamp() AND r.manual AND r.task_id IS NULL AND r.automation_id IS NULL FOR SHARE OF c,r")
        .bind(run.id()).bind(run.lease()).bind(run.owner()).bind(run.chat()).bind(turn).fetch_optional(&mut *tx).await?;
    if live.is_none() {
        return Err(Error::conflict(
            "Image generation lost its active chat turn.",
        ));
    }
    files::link(&mut tx, run, pending, "file.generated").await?;
    tx.commit().await?;
    Ok(())
}
