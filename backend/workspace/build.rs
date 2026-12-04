fn main() {
    // Report the Rust compiler used to produce the deployed release.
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
    println!("cargo:rerun-if-changed=build.rs");
}
