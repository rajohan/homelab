use crate::{Result, command};
use std::{fs, path::Path, process::Command};

pub fn run(args: &[String]) -> Result {
    let (out, rest) = args.split_first().ok_or("Use linux OUT [all | host].")?;
    let all = match rest {
        [] => true,
        [kind] if kind == "all" => true,
        [kind] if kind == "host" => false,
        _ => return Err("Use linux OUT [all | host].".into()),
    };
    if !cfg!(target_os = "linux") {
        return Err("Linux release binaries must be built on Linux.".into());
    }
    let out = Path::new(out);
    fs::create_dir_all(out)?;
    let mut build = Command::new("cargo");
    build.args([
        "build",
        "--release",
        "--locked",
        "--package",
        "homelab-host",
    ]);
    let mut bins = vec!["homelab-host"];
    if all {
        // Compile the packaging tools and daemons together so Cargo shares one
        // dependency graph for TLS and the rest of the release.
        build.args([
            "--no-default-features",
            "--features",
            "homelab-xtask/runtime",
        ]);
        for package in [
            "homelab-xtask",
            "homelab-workspace",
            "homelab-backend",
            "homelab-db",
            "homelab-auth",
            "homelab-release",
            "mira-egress",
        ] {
            build.args(["--package", package]);
        }
        bins.extend([
            "homelab-xtask",
            "homelab-check",
            "homelab-workspace",
            "homelab-backend",
            "homelab-db",
            "homelab-auth",
            "mira-browser",
            "mira-egress",
            "homelab-release",
        ]);
    } else {
        build.args(["--bin", "homelab-host"]);
    }
    command(&mut build)?;
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "target".into())
        .join("release");
    for bin in bins {
        fs::copy(target.join(bin), out.join(bin))?;
    }
    // A recipient with another C library runs the certificate receiver: link it alone
    // statically, on the dependencies that were just built.
    command(Command::new("cargo").args([
        "rustc",
        "--release",
        "--locked",
        "--package",
        "homelab-host",
        "--bin",
        "homelab-certificate-receive",
        "--",
        "-C",
        "target-feature=+crt-static",
    ]))?;
    fs::copy(
        target.join("homelab-certificate-receive"),
        out.join("homelab-certificate-receive"),
    )?;
    command(
        Command::new("rustc")
            .args([
                "--edition",
                "2024",
                "-C",
                "opt-level=s",
                "-C",
                "strip=symbols",
                "-C",
                "target-feature=+crt-static",
                "backend/host/src/bin/homelab-core-restart.rs",
                "-o",
            ])
            .arg(out.join("homelab-core-restart")),
    )
}
