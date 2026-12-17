//! Site-only dependencies. An enabled route is evidence of potential impact,
//! not a live connection or a measurement of service occupancy.
use super::{Asset, Focus, Impact, Inventory, Relation};
use serde_json::Value;
use std::sync::LazyLock;

static UNITS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../host/files/all/etc/homelab-native-resources.json"
    ))
    .expect("native unit inventory")
});
static MAIN: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../host/files/main/etc/homelab/app-health.json"
    ))
    .expect("main app inventory")
});

pub(super) fn belongs(app: &Asset, source: &str, unit: &str) -> bool {
    let project = app.project.as_deref().unwrap_or_default();
    UNITS[source].as_array().into_iter().flatten().any(|r| {
        r["project"] == project
            && r["service"] == app.name
            && r["units"][unit].is_boolean()
    }) || match (source, project, unit) {
        ("main", "homelab-dashboard", _) if app.name == "worker" => {
            unit == "homelab-dashboard-worker.service"
        }
        ("main", "homelab-dashboard", _) => {
            unit == format!("homelab-{}.service", app.name)
        }
        ("edge", "homelab-auth", "homelab-auth.service") => app.name == "auth",
        _ => false,
    }
}

fn database(app: &Asset) -> bool {
    let name = match (
        app.host.as_deref(),
        app.project.as_deref(),
        app.name.as_str(),
    ) {
        (Some("main"), Some("homelab-dashboard"), "mira" | "worker" | "dashboard") => {
            "homelab_dashboard"
        }
        (Some("edge"), Some("homelab-auth"), "auth") => "homelab_auth",
        (Some("db"), Some("homelab-native"), "pgadmin") => "pgadmin_config",
        (Some("main"), Some("homelab-services" | "homelab-tools"), name) => name,
        (Some("nextcloud"), Some("homelab-native"), "nextcloud") => "nextcloud",
        _ => return false,
    };
    const ROUTES: &[&str] = include!(concat!(env!("OUT_DIR"), "/database_routes.rs"));
    ROUTES.contains(&name)
}

fn network(app: &Asset, data: &Inventory, result: &mut Impact) {
    if app.host.as_deref() != Some("main") {
        return;
    }
    for project in MAIN["projects"].as_array().into_iter().flatten() {
        if project["project"].as_str() != app.project.as_deref() {
            continue;
        }
        let ns = &project["namespace"];
        let Some(provider) = ns["provider"].as_str() else {
            continue;
        };
        let deps = ns["dependents"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>();
        for peer in data
            .applications
            .iter()
            .filter(|a| a.host == app.host && a.project == app.project)
        {
            if app.name == provider && deps.contains(&peer.name.as_str()) {
                result.add(peer, Relation::Dependent, "Shared network");
            } else if peer.name == provider && deps.contains(&app.name.as_str()) {
                result.add(peer, Relation::Provider, "Shared network");
            }
        }
    }
}

pub(super) fn connect(
    data: &Inventory,
    focus: &Focus<'_>,
    sources: &[&str],
    result: &mut Impact,
) -> (bool, bool) {
    let unit = focus.unit.as_deref();
    let on = |host: &str, units: &[&str]| {
        focus.app.is_none()
            && sources.contains(&host)
            && unit.is_none_or(|u| units.contains(&u))
    };
    let selected = |host: &str, project: &str, name: &str| {
        focus.app.is_some_and(|a| {
            a.host.as_deref() == Some(host)
                && a.project.as_deref() == Some(project)
                && a.name == name
        })
    };
    let db = on(
        "db",
        &[
            "postgresql@19-main.service",
            "postgresql.service",
            "homelab-pgbouncer.service",
        ],
    );
    let docker = on("main", &["containerd.service", "docker.service"]);
    if let Some(app) = focus.app {
        network(app, data, result);
        if database(app)
            && let Some(host) = data.host("db")
        {
            result.add(host, Relation::Provider, "Database route");
        }
    }
    for a in &data.applications {
        if db && database(a) {
            result.add(a, Relation::Dependent, "Database route");
        } else if docker
            && a.host.as_deref() == Some("main")
            && a.resource_source.as_deref() == Some("container")
        {
            result.add(a, Relation::Dependent, "Container runtime");
        }
    }
    let dns = ["AdGuardHome.service", "keepalived.service"];
    for (local, partner) in [("adguard", "sentinel"), ("sentinel", "adguard")] {
        if on(local, &dns)
            || selected(local, "homelab-native", "adguard-home")
            || selected(local, "homelab-native", "keepalived")
        {
            if let Some(host) = data.host(partner) {
                result.add(host, Relation::Peer, "DNS peer");
            }
            result.note("Check DNS on the other resolver before restarting. Host health alone does not verify DNS.");
        }
    }
    if db {
        result.note(
            "Database routes show configured clients. Live connections may differ.",
        );
    }
    if on("edge", &["homelab-auth.service", "traefik-edge.service"])
        || selected("edge", "homelab-auth", "auth")
    {
        result.note("New sign-ins and protected requests may be interrupted.");
    }
    if on("nas", &["smbd.service"]) || selected("nas", "homelab-native", "samba") {
        result.note("Shared files may become unavailable. Connected file clients are not measured.");
    }
    if on(
        "pbs",
        &["proxmox-backup.service", "proxmox-backup-proxy.service"],
    ) {
        result.note("Check backup, verification and restore activity on PBS.");
    }
    let dashboard = db
        || docker
        || on("main", &["homelab-dashboard.service", "nginx.service"])
        || selected("main", "homelab-dashboard", "dashboard")
        || on("edge", &["traefik-edge.service"]);
    let mira = db
        || docker
        || on("main", &["homelab-mira.service"])
        || selected("main", "homelab-dashboard", "mira");
    (dashboard, mira)
}
