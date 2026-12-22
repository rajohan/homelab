//! The two programs from the host tool's release archive that run inside Home
//! Assistant. They follow the release of the host tool on the hypervisor: each is
//! current when its SHA-256 is the one that release's archive lists.
use super::{
    Session,
    card::{digest, file_size},
};
use crate::{Result, native};
use serde_json::{Value, json};
use std::time::Duration;

struct Program {
    id: &'static str,
    name: &'static str,
    file: &'static str,
    directory: &'static str,
    mode: &'static str,
    /// A call that changes nothing: its argument, exit code and the line it prints.
    probe: [&'static str; 3],
}
const PROGRAMS: [Program; 2] = [
    Program {
        id: "ha:program:certificate-receive",
        name: "Certificate receiver",
        file: "homelab-certificate-receive",
        directory: "/share/homelab-certificates",
        mode: "700",
        probe: [
            "unexpected",
            "2",
            "The certificate arrives on standard input; there are no options.",
        ],
    },
    Program {
        id: "ha:program:core-restart",
        name: "Core restart observer",
        file: "homelab-core-restart",
        directory: "/config/homelab",
        mode: "755",
        probe: ["", "1", "Use required or clear."],
    },
];
const LIMIT: u64 = 64 << 20;

// The guest owns the filesystem. It downloads the archive itself, because the guest
// agent takes at most 1 MiB of input. The lock, both comparisons and the rename stay in
// one guest process, and every changing value is its own argument. The new file has to
// run and answer its probe before it replaces the installed one, so a program that
// cannot start here is never activated and there is nothing to put back.
pub(super) const REPLACE: &str = r#"
set -eu
directory=$1; name=$2; old=$3; new=$4; url=$5; archive=$6; size=$7; mode=$8; machine=$9
shift 9
probe=$1; status=$2; answer=$3
[ "$(uname -m)" = "$machine" ] || exit 1
[ "$(realpath "$directory")" = "$directory" ] && cd "$directory" || exit 1
exec 9<.
flock -n 9
matches() {
    if [ "$2" = absent ]; then
        [ ! -L "$1" ] && [ ! -e "$1" ]
        return
    fi
    [ ! -L "$1" ] && [ -f "$1" ] && [ "$(sha256sum "$1" | cut -d' ' -f1)" = "$2" ]
}
matches "$name" "$old" || exit 1
stage=$(mktemp -d .program-update.XXXXXXXX)
trap 'rm -f "$stage/archive" "$stage/$name"; rmdir "$stage"' EXIT
curl --disable --silent --show-error --fail --location --proto '=https' --proto-redir '=https' --max-time 60 --max-filesize "$size" --output "$stage/archive" -- "$url"
[ "$(wc -c < "$stage/archive")" -eq "$size" ] && matches "$stage/archive" "$archive" || exit 1
tar -xzf "$stage/archive" -C "$stage" "$name"
matches "$stage/$name" "$new" || exit 1
chown 0:0 "$stage/$name"
chmod "$mode" "$stage/$name"
sync -f "$stage"
code=0
said=$("$stage/$name" ${probe:+"$probe"} 2>&1 < /dev/null) || code=$?
[ "$code" -eq "$status" ] && [ "$said" = "$answer" ] || exit 1
matches "$name" "$old" || exit 1
if [ "$old" = absent ]; then
    # BusyBox supports linking into the current directory without replacement.
    ln "$stage/$name" .
else
    mv -f "$stage/$name" "$name"
fi
sync -f .
"#;

async fn checksum(session: &Session, program: &Program) -> Result<String> {
    let path = format!("{}/{}", program.directory, program.file);
    file_size(session, &path, LIMIT).await?;
    let output = session.container(&["sha256sum", &path]).await?;
    let sum = output.split_whitespace().next().filter(|s| digest(s));
    Ok(sum.ok_or("Missing program checksum")?.into())
}

/// The release a file belongs to, or the start of its checksum when this host has not
/// seen that release.
fn label(archives: &[native::Archive], program: &Program, sum: &str) -> String {
    archives
        .iter()
        .find(|a| a.programs.get(program.file).is_some_and(|s| s == sum))
        .map_or_else(|| format!("build {}", &sum[..12]), |a| a.version.clone())
}

pub(super) async fn observe(session: &Session, selected: Option<&str>) -> Vec<Value> {
    let wait = session
        .remaining()
        .map_or(Duration::ZERO, |t| {
            t.saturating_sub(Duration::from_secs(20))
        })
        .min(Duration::from_secs(45));
    let archives = tokio::time::timeout(wait, native::archives()).await;
    let archives = archives.ok().and_then(Result::ok).unwrap_or_default();
    let mut items = Vec::new();
    for program in &PROGRAMS {
        if selected.is_some_and(|id| id != program.id) {
            continue;
        }
        let mut item = json!({"id":program.id,"name":program.name,"kind":"application","installed":"Unknown","available":null,"status":"unknown","candidateVerified":false});
        if let Ok(sum) = checksum(session, program).await
            && let Some(own) = archives.first()
            && let Some(wanted) = own.programs.get(program.file)
        {
            item["installed"] = label(&archives, program, &sum).into();
            item["available"] = own.version.clone().into();
            item["status"] = if sum == *wanted {
                "current"
            } else {
                "available"
            }
            .into();
            item["candidateVerified"] = true.into();
            item["availableChecksum"] = wanted.clone().into();
        }
        items.push(item);
    }
    items
}

pub(super) fn known(item: &str) -> bool {
    PROGRAMS.iter().any(|p| p.id == item)
}

pub(super) async fn install(
    session: &Session,
    item: &str,
    expected: &str,
    wanted: &str,
    approved: &str,
    preview: Option<&homelab_versions::preview::Archives>,
    automatic: bool,
) -> Result<Value> {
    let program = PROGRAMS
        .iter()
        .find(|p| p.id == item)
        .ok_or("unknown_ha_component")?;
    let archives = native::archives().await?;
    let own = archives.first().ok_or("ha_program_candidate_changed")?;
    let old = checksum(session, program).await?;
    let stable_major = |s: &str| {
        homelab_versions::product::parse(s)
            .filter(|v| v.build == homelab_versions::product::STABLE)
            .map(|v| v.core[0])
    };
    if own.version != wanted
        || preview.is_some_and(|p| {
            p.digest(wanted, &own.architecture) != Some(own.digest.as_str())
        })
        || own.programs.get(program.file).map(String::as_str) != Some(approved)
        || label(&archives, program, &old) != expected
        || old == approved
        || automatic
            && stable_major(expected)
                .zip(stable_major(wanted))
                .is_none_or(|(a, b)| a != b)
    {
        return Err("ha_program_candidate_changed".into());
    }
    let machine = match own.architecture.as_str() {
        "amd64" => "x86_64",
        _ => "aarch64",
    };
    session.verify_guest().await?;
    session
        .container(&[
            "/bin/sh",
            "-c",
            REPLACE,
            "ha-program",
            program.directory,
            program.file,
            &old,
            approved,
            &own.url(),
            &own.digest,
            &own.size.to_string(),
            program.mode,
            machine,
            program.probe[0],
            program.probe[1],
            program.probe[2],
        ])
        .await?;
    if checksum(session, program).await? != approved {
        return Err("ha_program_unverified".into());
    }
    Ok(json!({"installed":wanted,"health":"passed"}))
}
