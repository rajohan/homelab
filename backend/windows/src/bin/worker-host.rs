fn main() {
    #[cfg(windows)]
    let code = homelab_windows::worker::run().unwrap_or(1);
    #[cfg(not(windows))]
    let code = 1;
    std::process::exit(code)
}
