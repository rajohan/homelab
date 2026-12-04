#![cfg_attr(windows, windows_subsystem = "windows")]
fn main() {
    #[cfg(windows)]
    let code = homelab_windows::consent::run().unwrap_or_else(|_| {
        eprintln!("Mira local computer consent is unavailable.");
        1
    });
    #[cfg(not(windows))]
    let code = 2;
    std::process::exit(code)
}
