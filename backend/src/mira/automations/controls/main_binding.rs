use super::*;
use std::path::Path;

use homelab_workspace::check::Egress;
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(in crate::mira) struct Target {
    kind: String,
    pub(in crate::mira) owner: String,
    pub(in crate::mira) host_id: Uuid,
    pub(in crate::mira) image_id: String,
    pub(in crate::mira) egress: Egress,
    #[serde(skip_serializing)]
    pub(in crate::mira) release_previous_binding: Option<Box<Target>>,
}
fn digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
}
fn image(s: &str) -> bool {
    s.strip_prefix("sha256:").is_some_and(digest)
}
impl Target {
    pub(in crate::mira) fn hash(&self) -> Result<String, Error> {
        crate::mira::turns::fingerprint(&("local-code-v1", self))
    }
    pub(in crate::mira) fn valid(&self) -> bool {
        self.kind == "main"
            && !self.owner.is_empty()
            && self.owner.len() <= 320
            && image(&self.image_id)
            && self.egress.valid()
    }
}
pub(in crate::mira) fn hash(owner: &str) -> Result<Option<String>, Error> {
    Ok(record(owner)?.map(|(_, hash)| hash))
}
pub(in crate::mira) fn record(owner: &str) -> Result<Option<(Value, String)>, Error> {
    let Some(target) = configured()? else {
        return Ok(None);
    };
    if target.owner != owner {
        return Ok(None);
    }
    Ok(Some((serde_json::to_value(&target)?, target.hash()?)))
}
pub(in crate::mira) fn configured() -> Result<Option<Target>, Error> {
    let inline = std::env::var("HOMELAB_MIRA_LOCAL_CODE")
        .ok()
        .filter(|s| !s.is_empty());
    let file = std::env::var_os("HOMELAB_MIRA_LOCAL_CODE_FILE").filter(|s| !s.is_empty());
    let invalid = || Error::precondition("Main has an invalid code host configuration.");
    let bytes = match (inline, file) {
        (None, None) => return Ok(None),
        (Some(text), None) if text.len() <= 65_536 => text.into_bytes(),
        (None, Some(file)) if Path::new(&file).is_absolute() => {
            crate::mira::codex::read_regular(Path::new(&file), 65_536)?
        }
        _ => return Err(invalid()),
    };
    let target: Target = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if !target.valid()
        || target.release_previous_binding.as_ref().is_some_and(|old| {
            old.release_previous_binding.is_some()
                || !old.valid()
                || old.owner != target.owner
                || old.host_id != target.host_id
                || old.egress.network_id != target.egress.network_id
        })
    {
        return Err(invalid());
    }
    Ok(Some(target))
}

pub(in crate::mira) async fn permission(
    connection: &mut sqlx::PgConnection,
    owner: &str,
    hash: &str,
) -> Result<Option<i32>, Error> {
    Ok(sqlx::query_scalar("SELECT s.version FROM mira_switches s WHERE s.owner=$1 AND s.key='code:main' AND s.enabled AND s.binding_hash=$2 AND EXISTS(
        SELECT FROM mira_integration_receivers h WHERE h.key=s.key AND h.binding_hash=s.binding_hash AND h.heartbeat_at>clock_timestamp()-interval '45 seconds')")
        .bind(owner).bind(hash).fetch_optional(connection).await?)
}
