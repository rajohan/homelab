fn main() {
    #[cfg(windows)]
    if homelab_windows::capture::run().is_ok() {
        return;
    }
    eprintln!("Mira window-only capture is unavailable.");
    std::process::exit(1);
}
