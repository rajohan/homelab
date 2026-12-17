//! Only host names and expected digests belong in the dashboard executable.
//! Compile the same inventory and rollout rules as the host tool at build time.
#[path = "host/src/host_files/manifest.rs"]
mod manifest;
#[path = "host/src/host_files/table.rs"]
mod table;
use manifest::{Entry, Rollout};
use std::{collections::BTreeSet, env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=host/src/host_files/manifest.rs");
    println!("cargo:rerun-if-changed=host/src/host_files/table.rs");
    println!("cargo:rerun-if-changed=host/files");
    let hosts: BTreeSet<_> = table::FILES.iter().flat_map(|entry| entry.hosts).collect();
    let digests: Vec<_> = hosts
        .into_iter()
        .map(|host| (host, manifest::catalog(host)))
        .collect();
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo build directory"));
    fs::write(output.join("host_catalog.rs"), format!("&{digests:?}"))
        .expect("write host catalog");

    // Only the database labels are needed to match potential clients. Never
    // embed connection strings or pool configuration in the running service.
    let routes = include_str!("host/files/all/etc/homelab-database/pgbouncer.ini")
        .lines()
        .skip_while(|line| line.trim() != "[databases]")
        .skip(1)
        .take_while(|line| !line.trim().starts_with('['))
        .filter_map(|line| line.split_once('=').map(|(key, _)| key.trim()))
        .filter(|name| !name.is_empty() && !name.starts_with([';', '#']))
        .collect::<Vec<_>>();
    fs::write(output.join("database_routes.rs"), format!("&{routes:?}"))
        .expect("write database route names");
}
