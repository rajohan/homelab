//! The same restricted receiver as homelab-host, linked statically for
//! Home Assistant's SSH app. Only this variant accepts the app's root account.
#[cfg(target_os = "linux")]
#[path = "../ssh_access.rs"]
mod ssh_access;

fn main() {
    #[cfg(target_os = "linux")]
    {
        let args = std::env::args_os().skip(1).collect::<Vec<_>>();
        let result = match &args[..] {
            [] => ssh_access::run(true),
            [arg] if arg == "restore-terminal" => {
                ssh_access::recovery::restore("ha", true)
            }
            _ => Err(std::io::ErrorKind::InvalidInput.into()),
        };
        if result.is_ok() {
            return;
        }
    }
    eprintln!("Use the paired SSH access command.");
    std::process::exit(2);
}
