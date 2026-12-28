//! Optional, host-local Meshnet recovery. A missing interface is a reason to
//! investigate. Only a signed-out account and the enrolled credential permit login.
mod identity;
mod login;

use crate::{
    command,
    digest::bytes_hash,
    local::{self, Fault},
    secrets,
};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path, time::Duration};
use tokio::process::Command;

type Outcome<T> = Result<T, Fault>;
const PIN: &str = "/etc/homelab-secrets/meshnet.json";
const RUNTIME: &str = "/run/homelab-meshnet";
const ATTEMPT: &str = "/var/lib/homelab-meshnet/last-attempt";
const PEERS: &[&str] = &["meshnet", "peer", "list"];
const SIGNED_OUT: &str = "You're not logged in.";
const UNKNOWN: Fault = Fault("NordVPN state is uncertain; check the gateway privately");
const CHANGED: Fault = Fault("Meshnet enrollment does not match this gateway");
const UNVERIFIED: Fault =
    Fault("Meshnet recovery could not verify the gateway and its grants");

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Enrollment {
    machine: String,
    account: String,
    gateway: String,
    credential: String,
}

fn cli(home: &Path, args: &[&str]) -> Outcome<Command> {
    let mut cmd =
        command::prepared("/usr/bin/nordvpn", args, true, None).map_err(|_| UNKNOWN)?;
    // The CLI refuses to start without an existing home directory.
    cmd.env("HOME", home);
    Ok(cmd)
}

async fn query(home: &Path, args: &[&str]) -> Outcome<(bool, String)> {
    let (status, output, _) =
        command::capture_command(cli(home, args)?, None, Duration::from_secs(9))
            .await
            .map_err(|_| UNKNOWN)?;
    match status.code() {
        Some(0) => Ok((true, output)),
        Some(1) => Ok((false, output)),
        _ => Err(UNKNOWN),
    }
}

async fn success(home: &Path, args: &[&str]) -> Outcome<String> {
    match query(home, args).await? {
        (true, output) => Ok(output),
        _ => Err(UNKNOWN),
    }
}

async fn guards(host: &str) -> Outcome<()> {
    // Do not wake a stopped daemon via socket activation or restart any prerequisite.
    for unit in [
        "nordvpnd.service",
        "meshnet-dns.service",
        "homelab-mesh-forward.service",
    ] {
        if host == "mesh" && unit == "homelab-mesh-forward.service" {
            continue;
        }
        let (status, _) = command::capture_with_timeout(
            "/usr/bin/systemctl",
            ["is-active", unit],
            false,
            Duration::from_secs(3),
        )
        .await
        .map_err(|_| UNKNOWN)?;
        if !status.success() {
            return Err(Fault("Meshnet prerequisites are not active"));
        }
    }
    Ok(())
}

async fn enabled(home: &Path) -> Outcome<bool> {
    let settings = success(home, &["settings"]).await?;
    if identity::field(&settings, "Auto-connect: ")? != "disabled"
        || identity::field(&settings, "Kill Switch: ")? != "disabled"
        || identity::field(&settings, "Protocol: ")? != "NordLynx"
        || identity::field(&settings, "Post-quantum VPN: ")? != "disabled"
        || identity::field(&settings, "Firewall: ")? != "enabled"
        || identity::field(&settings, "Routing: ")? != "enabled"
        || !matches!(
            identity::field(&settings, "User Consent: ")?,
            "enabled" | "disabled"
        )
    {
        return Err(Fault("Unexpected NordVPN connection policy"));
    }
    match identity::field(&settings, "Meshnet: ")? {
        "enabled" => Ok(true),
        "disabled" => Ok(false),
        _ => Err(UNKNOWN),
    }
}

fn interface() -> Outcome<bool> {
    Ok(Path::new("/sys/class/net/nordlynx").try_exists()?)
}

async fn account(home: &Path) -> Outcome<String> {
    identity::account(&success(home, &["account"]).await?)
}

async fn gateway(home: &Path) -> Outcome<String> {
    if !interface()? || !enabled(home).await? {
        return Err(UNVERIFIED);
    }
    identity::gateway(&success(home, PEERS).await?)
}

async fn signed_out(home: &Path) -> Outcome<bool> {
    // In particular, "Meshnet is not enabled" with a live account is a pause.
    let (ok, peers) = query(home, PEERS).await?;
    if ok || peers.trim() != SIGNED_OUT {
        if !ok
            && peers.trim()
                == "Meshnet is not enabled. Use the \"nordvpn set meshnet on\" command to enable it."
        {
            return Ok(false);
        }
        return Err(UNKNOWN);
    }
    let (ok, details) = query(home, &["account"]).await?;
    if !ok && details.trim() == SIGNED_OUT {
        return Ok(true);
    }
    Err(UNKNOWN)
}

async fn wait_for_gateway(home: &Path, pin: &Enrollment) -> Outcome<()> {
    for _ in 0..5 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if interface()? {
            match gateway(home).await {
                Ok(id) if id == pin.gateway && account(home).await? == pin.account => {
                    return Ok(());
                }
                Ok(_) => break,
                Err(_) => continue,
            }
        }
    }
    Err(UNVERIFIED)
}

async fn reconcile(
    host: &str,
    home: &Path,
    pin: &Enrollment,
    receipt: login::Receipt,
) -> Outcome<()> {
    // The interface and switch were both off before this login. Nord may
    // restore the switch itself, or finish enabling it after a CLI timeout.
    let verify = async {
        guards(host).await?;
        if account(home).await? != pin.account {
            return Err(CHANGED);
        }
        if !enabled(home).await? {
            // A late or uncertain result authorizes verification and cleanup
            // only. Never repeat an activation or override a subsequent pause.
            if matches!(receipt, login::Receipt::Uncertain) {
                return Err(UNVERIFIED);
            }
            success(home, &["set", "meshnet", "on"]).await?;
        }
        wait_for_gateway(home, pin).await
    };
    let result = tokio::time::timeout(Duration::from_secs(55), verify)
        .await
        .unwrap_or(Err(UNVERIFIED));
    if result.is_err() && (interface()? || enabled(home).await.unwrap_or(true)) {
        success(home, &["set", "meshnet", "off"])
            .await
            .map_err(|_| Fault("Could not disable an unverified Meshnet connection"))?;
    }
    result?;
    fs::remove_file(ATTEMPT)?;
    Ok(())
}

async fn recover(host: &str, home: &Path, pin: &Enrollment) -> Outcome<()> {
    let last = Path::new(ATTEMPT);
    if interface()? {
        if last.try_exists()? {
            return reconcile(host, home, pin, login::Receipt::Uncertain).await;
        }
        return Ok(());
    }
    guards(host).await?;
    if !signed_out(home).await? {
        if last.try_exists()? {
            return Err(UNVERIFIED);
        }
        return Ok(());
    }
    if last.try_exists()?
        && last.metadata()?.modified()?.elapsed().unwrap_or_default()
            < Duration::from_secs(1800)
    {
        return Err(Fault("Waiting before another Meshnet login attempt"));
    }
    if enabled(home).await? {
        return Err(UNKNOWN);
    }
    tokio::time::sleep(Duration::from_secs(3)).await;
    let token = secrets::meshnet_token(home).await?;
    if pin.credential != bytes_hash(token.as_bytes()) {
        return Err(CHANGED);
    }
    guards(host).await?;
    if identity::machine()? != pin.machine
        || enabled(home).await?
        || !signed_out(home).await?
        || interface()?
    {
        return Err(UNKNOWN);
    }
    let receipt = login::sign_in(home, &token, last).await?;
    reconcile(host, home, pin, receipt).await?;
    println!("Recovered the enrolled Meshnet gateway and verified peer permissions.");
    Ok(())
}

pub(crate) async fn run(action: &str) -> Outcome<()> {
    let host = crate::short_hostname()?;
    if !local::root() || !matches!(host.as_str(), "mesh" | "sentinel") {
        return Err(Fault("Meshnet recovery requires root on a gateway"));
    }
    let lock = fs::File::open("/etc/homelab-secrets")?;
    lock.try_lock()
        .map_err(|_| Fault("Meshnet enrollment or recovery already running"))?;
    let recovering = action == "recover";
    let dir = if recovering { RUNTIME } else { "/run" };
    let tmp = tempfile::Builder::new()
        .prefix("meshnet-")
        .tempdir_in(dir)?;
    let home = tmp.path();
    let machine = identity::machine()?;
    if action == "enroll" {
        guards(&host).await?;
        let pin = Enrollment {
            machine,
            account: account(home).await?,
            gateway: gateway(home).await?,
            credential: bytes_hash(secrets::meshnet_token(home).await?.as_bytes()),
        };
        local::write(
            Path::new(PIN),
            ".meshnet-",
            &serde_json::to_vec(&pin)?,
            0o600,
            Some(0),
        )?;
        println!("Enrolled the current Meshnet gateway. Timer state unchanged.");
        return Ok(());
    }
    let pin: Enrollment =
        serde_json::from_str(&secrets::owned_file(Path::new(PIN), true)?)?;
    if machine != pin.machine {
        return Err(CHANGED);
    }
    if recovering {
        return recover(&host, home, &pin).await;
    }
    if action != "check" {
        return Err(Fault("Use meshnet enroll, check or recover"));
    }
    guards(&host).await?;
    if account(home).await? != pin.account
        || gateway(home).await? != pin.gateway
        || bytes_hash(secrets::meshnet_token(home).await?.as_bytes()) != pin.credential
    {
        return Err(CHANGED);
    }
    println!("Meshnet enrollment, credential and gateway permissions match.");
    Ok(())
}
