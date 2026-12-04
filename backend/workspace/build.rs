use std::{collections::BTreeSet, fs};

fn main() {
    // Empty provider images use the same default compiler as the released verifier.
    let compiler =
        std::process::Command::new(std::env::var_os("RUSTC").expect("Cargo compiler"))
            .arg("--version")
            .output()
            .expect("Rust compiler version");
    assert!(compiler.status.success());
    let version = std::str::from_utf8(&compiler.stdout)
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap();
    println!("cargo:rustc-env=HOMELAB_CHECK_RUST_VERSION={version}");
    println!("cargo:rerun-if-changed=../../bun.lock");
    println!("cargo:rerun-if-changed=../../.bun-version");
    let version = fs::read_to_string("../../.bun-version").expect("Bun version pin");
    let package = format!("@oven/bun-linux-x64@{}", version.trim());
    let lock = fs::read_to_string("../../bun.lock").expect("Bun package lock");

    // Bun serializes each resolved package tuple on one line. Read only the selected
    // tuple: the enclosing JSONC document may have trailing commas and comments.
    let mut digests = BTreeSet::new();
    for line in lock.lines().filter(|line| line.contains(&package)) {
        let Some((_, value)) = line.trim().split_once(':') else {
            continue;
        };
        let Ok((name, _, _, integrity)) =
            serde_json::from_str::<(String, String, serde_json::Value, String)>(
                value.trim().trim_end_matches(','),
            )
        else {
            continue;
        };
        if name == package {
            let digest = integrity
                .strip_prefix("sha512-")
                .expect("Bun SHA-512 integrity");
            assert!(
                digest.len() == 88 && digest.ends_with("=="),
                "Invalid Linux Bun integrity"
            );
            digests.insert(digest.to_owned());
        }
    }
    assert_eq!(
        digests.len(),
        1,
        "Expected one integrity value for the pinned Linux Bun"
    );
    println!(
        "cargo:rustc-env=HOMELAB_LINUX_BUN_SHA512={}",
        digests.first().unwrap()
    );
}
