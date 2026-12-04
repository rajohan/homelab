use super::*;

// The guest owns the filesystem. Keep the lock, comparison and rename in the
// same guest process. All changing values are passed as separate argv entries.
const ACTIVATE: &str = r#"
set -eu
vendor=$1; registry=$2; manifest_hash=$3; registry_hash=$4
old=$5; old_hash=$6; new=$7; new_hash=$8; size=$9
shift 9
url=$1; manifest=$2; obsolete=$3; obsolete_hash=$4
[ "$(realpath "$vendor")" = "$vendor" ] && cd "$vendor" || exit 1
exec 9<.
flock -n 9
matches() {
    [ ! -L "$1" ] && [ -f "$1" ] && [ "$(sha256sum "$1" | cut -d' ' -f1)" = "$2" ]
}
unchanged() {
    matches manifest.json "$manifest_hash" && matches "$registry" "$registry_hash" && matches "$old" "$old_hash"
}
unchanged || exit 1
stage=$(mktemp -d .card-update.XXXXXXXX)
trap 'rm -f "$stage/asset" "$stage/manifest"; rmdir "$stage"' EXIT
curl --disable --silent --show-error --fail --location --proto '=https' --proto-redir '=https' --max-time 22 --max-filesize "$size" --output "$stage/asset" -- "$url"
[ "$(wc -c < "$stage/asset")" -eq "$size" ] && matches "$stage/asset" "$new_hash" || exit 1
printf '%s\n' "$manifest" > "$stage/manifest"
chmod 644 "$stage/asset" "$stage/manifest"
if [ -e "$new" ] || [ -L "$new" ]; then
    matches "$new" "$new_hash" || exit 1
else
    ln "$stage/asset" "$new"
fi
sync -f .
unchanged && matches "$new" "$new_hash" || exit 1
mv -f "$stage/manifest" manifest.json
sync -f .
if [ -n "$obsolete" ] && matches "$obsolete" "$obsolete_hash"; then
    rm -f "$obsolete"
fi
"#;

pub(in crate::ha) async fn apply(
    session: &Session,
    expected: &str,
    wanted: &str,
    approved: &str,
    automatic: bool,
) -> Result<Value> {
    let old = version(expected).ok_or("invalid_card_version")?;
    let new = version(wanted).ok_or("invalid_card_version")?;
    if new <= old || automatic && new[0] != old[0] || !digest(approved) {
        return Err("ha_card_candidate_changed".into());
    }
    let reg = registration(session)
        .await?
        .ok_or("ha_card_not_registered")?;
    let (installed_version, old_hash) = installed(session).await?;
    let release = release().await?;
    if installed_version != expected
        || release.version != wanted
        || release.digest != approved
    {
        return Err("ha_card_candidate_changed".into());
    }
    let old_file = format!("bubble-card-{expected}.js");
    let new_file = format!("bubble-card-{wanted}.js");
    let (mut manifest, original) =
        document(session, &format!("{VENDOR}/manifest.json"), 65536).await?;
    let rows = manifest.as_array_mut().ok_or("invalid_card_manifest")?;
    let mut cards = rows.iter_mut().filter(|r| {
        r["name"]
            .as_str()
            .and_then(|s| s.strip_prefix("bubble-card-")?.strip_suffix(".js"))
            .and_then(version)
            .is_some()
    });
    let entry = cards.next().ok_or("missing_card_manifest")?;
    if cards.next().is_some() || entry["name"] != old_file || entry["sha256"] != old_hash
    {
        return Err("ha_card_manifest_changed".into());
    }
    let previous = entry["previous"].take();
    let obsolete = previous["name"]
        .as_str()
        .filter(|s| {
            *s != old_file
                && *s != new_file
                && s.strip_prefix("bubble-card-")
                    .and_then(|s| s.strip_suffix(".js"))
                    .and_then(version)
                    .is_some()
                && previous["sha256"].as_str().is_some_and(digest)
        })
        .unwrap_or("");
    entry["previous"] = json!({"name":old_file,"sha256":old_hash});
    entry["name"] = new_file.clone().into();
    entry["bytes"] = release.size.into();
    entry["sha256"] = approved.into();
    entry["source"] = release.url.clone().into();
    let updated = serde_json::to_string_pretty(&manifest)?;
    if updated.len() >= 65_536 {
        return Err("oversized_card_manifest".into());
    }
    session.verify_guest().await?;
    session
        .container(&[
            "/bin/sh",
            "-c",
            ACTIVATE,
            "ha-card",
            VENDOR,
            REGISTRY,
            &original,
            &reg,
            &old_file,
            &old_hash,
            &new_file,
            approved,
            &release.size.to_string(),
            &release.url,
            &updated,
            obsolete,
            previous["sha256"].as_str().unwrap_or(""),
        ])
        .await?;
    let (verified, sha) = installed(session).await?;
    if verified != wanted || sha != approved || registration(session).await?.is_none() {
        return Err("ha_card_unverified".into());
    }
    Ok(json!({"installed":verified,"health":"passed"}))
}
