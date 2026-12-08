//! `homelab-host certificate-receive` as a program of its own, linked statically for a
//! recipient whose distribution cannot run the host tool: Home Assistant's SSH container.
//! It needs the kernel, `/usr/bin/openssl` and the command that reloads the service.
#[cfg(unix)]
#[path = "../certificate_receive.rs"]
mod certificate_receive;
// Only what the receiver uses of these two is needed here.
#[cfg(unix)]
#[allow(dead_code)]
#[path = "../local.rs"]
mod local;
#[cfg(unix)]
#[allow(dead_code)]
#[path = "../python_json.rs"]
mod python_json;

#[cfg(unix)]
#[tokio::main(flavor = "current_thread")]
async fn main() {
    if std::env::args().len() != 1 {
        eprintln!("The certificate arrives on standard input; there are no options.");
        std::process::exit(2);
    }
    certificate_receive::run().await;
}

#[cfg(not(unix))]
fn main() {
    eprintln!("The certificate receiver runs on Linux.");
    std::process::exit(2);
}
