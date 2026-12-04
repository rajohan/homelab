fn main() {
    #[cfg(windows)]
    let code = homelab_windows::capture::fixture::run().unwrap_or_else(|error| {
        eprintln!("Capture fixture failed: {error}");
        1
    });
    #[cfg(not(windows))]
    let code = 2;
    std::process::exit(code)
}
