use std::path::PathBuf;
pub(super) const MAX_BYTES: u64 = 16 << 20;

/// Only the released, unprivileged Linux checker is ever uploaded as an executable.
pub(super) fn load() -> Result<Vec<u8>, &'static str> {
    let path = PathBuf::from(
        super::env_value("HOMELAB_MIRA_DAYTONA_PLATFORM_FILE")
            .unwrap_or_else(|| "/opt/homelab/check".into()),
    );
    if !path.is_absolute() {
        return Err("Expected an absolute path for the Daytona check program.");
    }
    let bytes = crate::mira::codex::read_regular(&path, MAX_BYTES)
        .map_err(|_| "Cannot read the packaged Daytona check program.")?;
    if bytes.len() < 64
        || !bytes.starts_with(b"\x7fELF\x02\x01\x01")
        || !matches!(u16::from_le_bytes([bytes[16], bytes[17]]), 2 | 3)
        || u16::from_le_bytes([bytes[18], bytes[19]]) != 62
    {
        return Err("The packaged Daytona checker must be a Linux x86_64 executable.");
    }
    Ok(bytes)
}
/// Stage the release program only for an exact fixed profile. Every other job
/// receives the shell text recorded in its approval.
pub(super) fn command(
    job: uuid::Uuid,
    content: &crate::mira::code_job::Content,
    image: Option<&super::Image>,
) -> Result<String, crate::Error> {
    use crate::mira::code_job::{CHECK_PREFIX, RETIRED_CHECK_PREFIX};
    if content.command.starts_with(RETIRED_CHECK_PREFIX) {
        return Err(crate::Error::precondition(
            "Review this check with the current release.",
        ));
    }
    let fixed = content
        .command
        .starts_with(CHECK_PREFIX)
        .then(|| content.fixed(job))
        .transpose()?;
    let Some(image) = image else {
        return Ok(content.command.clone());
    };
    let quote = |s: &str| format!("'{}'", s.replace('\'', "'\"'\"'"));
    let guard =
        "test \"$(/usr/bin/id -u)\" -ne 0 && exec /usr/bin/setpriv --no-new-privs --";
    let Some(profile) = fixed else {
        return Ok(format!("{guard} /bin/sh -c {}", quote(&content.command)));
    };
    if !crate::mira::proposals::valid_hash(&image.bootstrap_sha256) {
        return Err(super::control::invalid());
    }
    // Hash the opened inode used by exec. All subsequent argv entries come from the typed profile.
    const VERIFY: &str = r#"set -eu
p=$1; digest=$2; shift 2
test "$(/usr/bin/realpath -e -- "$p")" = "$p"
test -f "$p" && test "$(/usr/bin/stat -c %u -- "$p")" = "$(/usr/bin/id -u)" || exit 1
exec 3<"$p"
actual=$(/usr/bin/sha256sum </proc/self/fd/3)
test "${actual%% *}" = "$digest"
/usr/bin/chmod 500 /proc/self/fd/3
exec /proc/self/fd/3 "$@""#;
    Ok(format!(
        "{guard} /usr/bin/env -i PATH=/usr/local/bin:/usr/bin:/bin HOMELAB_MIRA_SANDBOX_PROFILE=homelab-check-v3 /bin/sh -c {} homelab /tmp/homelab-mira/{job}/check {} {}",
        quote(VERIFY),
        image.bootstrap_sha256,
        profile.arguments()
    ))
}
