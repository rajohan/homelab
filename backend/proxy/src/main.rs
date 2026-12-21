//! Linux browser egress appliance. Firewall installation precedes every listener.
mod dns;
mod network;
use std::{
    env, fs, io,
    path::Path,
    process::{Command, ExitCode, Stdio},
};

pub(crate) fn invalid() -> io::Error {
    io::Error::other("Invalid browser proxy configuration.")
}
fn dropped() -> Command {
    let mut c = Command::new("/usr/bin/setpriv");
    c.args([
        "--reuid=proxy",
        "--regid=proxy",
        "--init-groups",
        "--inh-caps=-all",
        "--ambient-caps=-all",
        "--bounding-set=-all",
        "--no-new-privs",
    ]);
    c
}
fn process_status(pid: u32, name: &str) -> io::Result<()> {
    let base = format!("/proc/{pid}/");
    if fs::read_to_string(base.clone() + "comm")?.trim_end() != name {
        return Err(invalid());
    }
    let status = fs::read_to_string(base + "status")?;
    let value = |key: &str| {
        status
            .lines()
            .find_map(|l| l.strip_prefix(key))
            .map(str::trim)
    };
    if !["CapInh:", "CapPrm:", "CapEff:", "CapBnd:", "CapAmb:"]
        .iter()
        .all(|f| value(f) == Some("0000000000000000"))
        || value("NoNewPrivs:") != Some("1")
        || !value("State:").is_some_and(|s| s.starts_with(['R', 'S']))
    {
        return Err(invalid());
    }
    Ok(())
}
fn health() -> io::Result<()> {
    process_status(1, "squid")?;
    // Squid stays alive when a reattached link no longer matches the firewall.
    for interface in ["browser", "external"] {
        let path = format!("/sys/class/net/{interface}/operstate");
        if !fs::read_to_string(path).is_ok_and(|state| state.trim() == "up") {
            return Err(io::Error::other(format!(
                "Required network interface {interface} is missing or down."
            )));
        }
    }
    if Path::new("/tmp/home-dns-required").try_exists()? {
        let pid = fs::read_to_string("/tmp/mira-dns.pid")?
            .trim()
            .parse::<u32>()
            .map_err(|_| invalid())?;
        process_status(pid, "mira-egress")?;
    }
    Ok(())
}
fn start(args: &[String]) -> io::Result<()> {
    let network = if args.is_empty() {
        None
    } else {
        Some(network::Network::parse(args)?)
    };
    let (squid, rules) = if let Some(n) = network {
        n.render(Path::new("/etc/mira-net"), Path::new("/tmp"))?;
        ("/tmp/connected-squid.conf", "/tmp/connected-egress.nft")
    } else {
        ("/etc/squid/squid.conf", "/etc/mira-egress.nft")
    };
    if !Command::new("/usr/sbin/nft")
        .args(["--file", rules])
        .status()?
        .success()
    {
        return Err(io::Error::other(
            "Could not install browser network policy.",
        ));
    }
    let resolver = if network.is_some_and(|n| n.mode == network::Mode::Connected) {
        network::write(Path::new("/tmp/home-dns-required"), "")?;
        Some(
            dropped()
                .args(["/usr/local/bin/mira-egress", "dns"])
                .args(args)
                .stdin(Stdio::null())
                .spawn()?,
        )
    } else {
        None
    };
    let mut proxy = dropped();
    // Write normal diagnostics to the inherited descriptor. Once unprivileged,
    // Squid cannot reopen the container runtime's pipe through /dev/stderr.
    proxy.args(["/usr/sbin/squid", "-N", "-d1", "-f", squid]);
    #[cfg(unix)]
    let err = std::os::unix::process::CommandExt::exec(&mut proxy);
    #[cfg(not(unix))]
    let err = io::Error::other("The browser proxy requires Linux.");
    if let Some(mut p) = resolver {
        let _ = p.kill();
        let _ = p.wait();
    }
    Err(err)
}
/// The health check runs under this name and answers Docker with plain text.
fn probe(program: &str) -> bool {
    Path::new(program).file_name().and_then(|f| f.to_str()) == Some("mira-egress-health")
}
fn run() -> io::Result<()> {
    let mut args = env::args();
    let program = args.next().ok_or_else(invalid)?;
    let args: Vec<_> = args.collect();
    if probe(&program) {
        return if args.is_empty() {
            health()
        } else {
            Err(invalid())
        };
    }
    if let [cmd, rest @ ..] = args.as_slice()
        && cmd == "dns"
    {
        let config = network::Network::parse(rest)?;
        if config.mode != network::Mode::Connected {
            return Err(invalid());
        }
        return tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(dns::serve(config));
    }
    start(&args)
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if env::args().next().is_some_and(|p| probe(&p)) {
                eprintln!("Browser proxy: {e}");
            } else {
                homelab_logging::init("mira-browser-proxy", env!("CARGO_CRATE_NAME"));
                tracing::error!(error = %e, "Browser proxy stopped with an error");
            }
            ExitCode::FAILURE
        }
    }
}
