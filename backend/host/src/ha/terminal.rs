//! Recovery runs only in the SSH app of the registered guest. Nothing
//! under Home Assistant Core, /config or /share holds a login program.
use super::{Guest, Session, programs::REPLACE};
use crate::{Result, native, ssh_access::recovery::Approval};
use homelab_versions::{product, targets::ha};
use std::time::Duration;

const RECEIVER: &str = "homelab-ssh-access";
const VERIFY: &str = r#"
set -eu
[ "$(id -u)" = 0 ]
[ "$(realpath /data)" = /data ]
[ "$(realpath /root/.ssh)" = /data/.ssh ]
[ "$(ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub | awk '{print $2}')" = "$1" ]
sshd -T | grep -E '^authorizedkeysfile (.* )?\.ssh/authorized_keys2( |$)' >/dev/null
shift
"#;
const CHECK: &str = r#"
cd /data
name=homelab-ssh-access
[ ! -L "$name" ]
if [ ! -e "$name" ]; then echo absent; exit; fi
[ -f "$name" ] && [ "$(stat -c '%u:%g:%a:%h' "$name")" = 0:0:700:1 ] || exit 1
sha256sum "$name" | cut -d' ' -f1
"#;
const ACTIVATE: &str = r#"
cd /data
name=homelab-ssh-access
[ ! -L "$name" ] && [ -f "$name" ] || exit 1
[ "$(stat -c '%u:%g:%a:%h' "$name")" = 0:0:700:1 ]
[ "$(sha256sum "$name" | cut -d' ' -f1)" = "$1" ]
printf '%s' "$2" | /data/homelab-ssh-access restore-terminal
"#;

async fn ssh_app(
    session: &Session,
    approval: &Approval,
    script: &str,
    args: &[&str],
) -> Result<String> {
    session.verify_guest().await?;
    // Recheck the app and the pinned host in the same invocation that acts.
    let script = format!("{VERIFY}{script}");
    let mut command = vec![
        "/usr/bin/docker",
        "exec",
        "app_core_ssh",
        "/bin/sh",
        "-c",
        &script,
        "ha-ssh",
        &approval.host_fingerprint,
    ];
    command.extend_from_slice(args);
    session.guest(&command).await
}

pub(crate) async fn restore(approval: &Approval) -> Result<()> {
    let session = Session::new(
        Guest {
            vmid: ha::VM_ID,
            guest: ha::GUEST_NAME.into(),
        },
        Duration::from_secs(120),
    )?;
    let current = ssh_app(&session, approval, CHECK, &[]).await?;
    let current = current.trim();
    let archives =
        tokio::time::timeout(session.remaining()?, native::archives()).await??;
    let own = archives.first().ok_or("missing_ssh_archive")?;
    let wanted = own.programs.get(RECEIVER).ok_or("missing_ssh_receiver")?;
    if current != wanted {
        // Only an absent or positively identified older receiver may be replaced.
        let candidate = product::parse(&own.version).ok_or("invalid_ssh_release")?;
        let previous = archives
            .iter()
            .filter(|a| a.programs.get(RECEIVER).is_some_and(|sum| sum == current))
            .filter_map(|a| product::parse(&a.version))
            .max();
        if current != "absent" && previous.is_none_or(|v| v >= candidate) {
            return Err("unrecognized_or_newer_ssh_receiver".into());
        }
        let machine = if own.architecture == "amd64" {
            "x86_64"
        } else {
            "aarch64"
        };
        ssh_app(
            &session,
            approval,
            REPLACE,
            &[
                "/data",
                RECEIVER,
                current,
                wanted,
                &own.url(),
                &own.digest,
                &own.size.to_string(),
                "700",
                machine,
                "unexpected",
                "2",
                "Use the paired SSH access command.",
            ],
        )
        .await?;
    }
    // Send only the validated public fields. The receiver rechecks its own
    // server fingerprint and the managed file before committing the rule.
    ssh_app(
        &session,
        approval,
        ACTIVATE,
        &[wanted, &serde_json::to_string(approval)?],
    )
    .await?;
    Ok(())
}
