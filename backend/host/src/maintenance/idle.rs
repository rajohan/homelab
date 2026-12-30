//! Last admission checks for explicitly supported unattended restarts.
//! An absent listener, a different owner or an unreadable socket table is not idle.
use super::{Approved, Intent, Location, SYSTEMCTL, Scope, bus, fields, invocation};

pub(super) async fn check(
    approved: &Approved,
    intent: &Intent,
    operator: Option<u32>,
) -> Result<(), &'static str> {
    if !matches!(intent.scope, Some(Scope::Local))
        || !matches!(approved.location, Location::Local)
        || !intent.required_only
    {
        return Err("usage-unknown");
    }
    if let Some(unit) = &intent.unit {
        if intent.receiver_version.is_some() {
            return super::receiver::verify(intent.invocation_id.as_deref(), true).await;
        }
        if !homelab_versions::targets::main_bus_unit(unit)
            || approved.unit.as_ref() != Some(unit)
            || intent.authority["id"] != "main-host"
            || intent.authority["connection"] != "main-apt"
            || intent.authority["systemBusProfile"] != "ubuntu-main"
            || !matches!(bus::Profile::local(), Ok(bus::Profile::Main))
        {
            return Err("usage-unknown");
        }
        // The bus itself already passed the full inspection in Approved::prepare.
        if !approved.system_bus() {
            bus::check_client(unit, operator.ok_or("usage-unknown")?)
                .await
                .map_err(|_| "bus-client-busy")?;
        }
        return Ok(());
    }
    if !homelab_versions::targets::monitored_exporter(
        approved.unit.as_deref(),
        &approved.recipe.health,
    ) || !approved.recipe.worker_independent
    {
        return Err("usage-unknown");
    }
    let expected = intent.invocation_id.as_deref().ok_or("usage-unknown")?;
    if idle_exporter().await? != expected {
        return Err("usage-unknown");
    }
    Ok(())
}

/// Return the checked invocation so an installer can compare both sides of a download.
pub(crate) async fn idle_exporter() -> Result<String, &'static str> {
    let status = Location::Local
        .run(
            &[
                SYSTEMCTL,
                "show",
                "-p",
                "ActiveState,InvocationID,MainPID",
                "--",
                "node-exporter.service",
            ],
            5,
        )
        .await
        .map_err(|_| "usage-unknown")?;
    let (pid, invocation) = listener(&status)?;
    let sockets = Location::Local
        .run(&["/usr/bin/ss", "-Hntap", "sport = :9100"], 5)
        .await
        .map_err(|_| "usage-unknown")?;
    check_sockets(&sockets, pid)?;
    Ok(invocation.to_owned())
}

/// A process ID alone can belong to a replacement instance of the same service.
pub(super) fn listener(status: &str) -> Result<(u32, &str), &'static str> {
    let service = fields(status);
    if service.get("ActiveState") != Some(&"active") {
        return Err("usage-unknown");
    }
    let invocation = service
        .get("InvocationID")
        .copied()
        .filter(|id| invocation(id))
        .ok_or("usage-unknown")?;
    let pid = service
        .get("MainPID")
        .and_then(|p| p.parse().ok())
        .filter(|p| *p > 1)
        .ok_or("usage-unknown")?;
    Ok((pid, invocation))
}

fn check_sockets(output: &str, pid: u32) -> Result<(), &'static str> {
    let mut listening = false;
    let owner = format!("users:((\"node_exporter\",pid={pid},fd=");
    for row in output.lines() {
        let mut fields = row.split_whitespace();
        match fields.next() {
            Some("TIME-WAIT") => continue,
            Some("LISTEN") if !listening => {
                let queued = fields.next().and_then(|q| q.parse::<u32>().ok());
                let backlog = fields.next().and_then(|q| q.parse::<u32>().ok());
                // Go can bind a dual-stack socket for --web.listen-address=0.0.0.0:9100.
                // ss reports the wildcard pair below even on an IPv4 scrape.
                let wildcard = matches!(
                    (fields.next(), fields.next()),
                    (Some("0.0.0.0:9100"), Some("0.0.0.0:*"))
                        | (Some("*:9100"), Some("*:*"))
                );
                if queued.is_none()
                    || backlog.is_none()
                    || !wildcard
                    || fields
                        .next()
                        .and_then(|s| s.strip_prefix(&owner))
                        .and_then(|s| s.strip_suffix("))"))
                        .and_then(|fd| fd.parse::<u32>().ok())
                        .is_none()
                    || fields.next().is_some()
                {
                    return Err("usage-unknown");
                }
                if queued != Some(0) {
                    return Err("service-in-use");
                }
                listening = true;
            }
            Some(
                "ESTAB" | "SYN-RECV" | "CLOSE-WAIT" | "FIN-WAIT-1" | "FIN-WAIT-2"
                | "LAST-ACK" | "CLOSING",
            ) => return Err("service-in-use"),
            _ => return Err("usage-unknown"),
        }
    }
    listening.then_some(()).ok_or("usage-unknown")
}
