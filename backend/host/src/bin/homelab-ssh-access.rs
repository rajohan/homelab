//! The same restricted receiver as homelab-host, linked statically for
//! Home Assistant's SSH app. Only this variant accepts the app's root account.
#[cfg(target_os = "linux")]
#[path = "../ssh_access.rs"]
mod ssh_access;

fn main() {
    #[cfg(target_os = "linux")]
    if std::env::args_os().len() == 1 && ssh_access::run(true).is_ok() {
        return;
    }
    eprintln!("Use the paired SSH access command.");
    std::process::exit(2);
}
