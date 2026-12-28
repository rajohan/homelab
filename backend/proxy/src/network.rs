use ipnet::{IpNet, Ipv4Net, Ipv6Net};
use std::{
    fs,
    io::{self, Write},
    net::{IpAddr, Ipv4Addr},
    path::Path,
};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Mode {
    Connected,
    Internet,
}

#[derive(Clone, Copy)]
pub(crate) struct Network {
    pub mode: Mode,
    pub resolver: Ipv4Addr,
    pub lan4: Ipv4Net,
    pub lan6: Ipv6Net,
    dev_host: Option<Ipv4Addr>,
}

// Operator configurations can specify a host, a prefix or an IPv4 network/host mask.
fn ipv4_network(value: &str) -> io::Result<Ipv4Net> {
    let Some((ip, mask)) = value.split_once('/') else {
        return value
            .parse::<Ipv4Addr>()
            .map(Into::into)
            .map_err(|_| crate::invalid());
    };
    let ip = ip.parse().map_err(|_| crate::invalid())?;
    if mask.bytes().all(|byte| byte.is_ascii_digit()) {
        let prefix = mask.parse().map_err(|_| crate::invalid())?;
        return Ipv4Net::new(ip, prefix).map_err(|_| crate::invalid());
    }
    let mask: Ipv4Addr = mask.parse().map_err(|_| crate::invalid())?;
    Ipv4Net::with_netmask(ip, mask)
        .or_else(|_| Ipv4Net::with_netmask(ip, !mask))
        .map_err(|_| crate::invalid())
}

impl Network {
    pub fn parse(args: &[String]) -> io::Result<Self> {
        let [mode, resolver, v4, v6, rest @ ..] = args else {
            return Err(crate::invalid());
        };
        let mode = match mode.as_str() {
            "connected" => Mode::Connected,
            "internet" => Mode::Internet,
            _ => return Err(crate::invalid()),
        };
        let parse = |_| crate::invalid();
        let resolver = resolver.parse::<Ipv4Addr>().map_err(parse)?;
        let lan4 = ipv4_network(v4)?;
        let lan6 = v6
            .parse::<Ipv6Net>()
            .or_else(|_| v6.parse::<std::net::Ipv6Addr>().map(Into::into))
            .map_err(|_| crate::invalid())?;
        if lan4.addr() != lan4.network()
            || lan6.addr() != lan6.network()
            || !lan4.network().is_private()
            || !lan4.broadcast().is_private()
            || !lan4.contains(&resolver)
            || lan6.prefix_len() < 7
            || !lan6.network().is_unique_local()
        {
            return Err(crate::invalid());
        }
        let dev_host = match rest {
            [] => None,
            [dev] if dev.is_empty() && mode == Mode::Connected => None,
            [dev] if mode == Mode::Connected => {
                let addr = dev.parse::<Ipv4Addr>().map_err(parse)?;
                if !addr.is_private() {
                    return Err(crate::invalid());
                }
                Some(addr)
            }
            _ => return Err(crate::invalid()),
        };
        Ok(Self {
            mode,
            resolver,
            lan4,
            lan6,
            dev_host,
        })
    }

    pub fn render(&self, templates: &Path, output: &Path) -> io::Result<()> {
        let home = self.mode == Mode::Connected;
        let dev_acl = match self.dev_host {
            Some(ip) => format!(
                "hosts_file /tmp/dev-hosts\nacl dev_host dstdomain localhost\nacl dev_ports port 3100 3101\nacl dev_target dst {ip}/32\nhttp_access allow dev_host dev_ports dev_target\nhttp_access deny dev_host"
            ),
            None => "acl dev_host dstdomain localhost\nhttp_access deny dev_host".into(),
        };
        let dev_network = self
            .dev_host
            .map(|ip| format!("ip daddr {ip} tcp dport {{ 3100, 3101 }} accept"))
            .unwrap_or_default();
        write(
            &output.join("dev-hosts"),
            &self
                .dev_host
                .map(|d| format!("{d} localhost\n"))
                .unwrap_or_default(),
        )?;
        for (source, dest) in [
            ("connected.conf.in", "connected-squid.conf"),
            ("connected.nft.in", "connected-egress.nft"),
        ] {
            let rules = fs::read_to_string(templates.join(source))?
                .replace("@dns@", &self.resolver.to_string())
                .replace(
                    "@squid_dns@",
                    &if home {
                        Ipv4Addr::LOCALHOST
                    } else {
                        self.resolver
                    }
                    .to_string(),
                )
                .replace("@lan4@", &self.lan4.to_string())
                .replace("@lan6@", &self.lan6.to_string())
                .replace(
                    "@allow_home@",
                    if home {
                        "http_access allow connected"
                    } else {
                        "http_access deny connected"
                    },
                )
                .replace("@allow_internet@", "http_access allow internet")
                .replace("@home@", if home { "accept" } else { "drop" })
                .replace("@internet@", "accept")
                .replace("@dev_acl@", &dev_acl)
                .replace("@dev_network@", &dev_network);
            write(&output.join(dest), &rules)?;
        }
        Ok(())
    }
}

/// Publish a whole file into the private tmpfs. Squid runs with a different UID.
pub(crate) fn write(path: &Path, data: &str) -> io::Result<()> {
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().ok_or_else(crate::invalid)?)?;
    file.write_all(data.as_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.as_file()
            .set_permissions(fs::Permissions::from_mode(0o644))?;
    }
    file.persist(path)?;
    Ok(())
}

pub(crate) struct Destinations {
    home: Network,
    mesh: Ipv4Net,
    restricted: Vec<IpNet>,
}
impl Destinations {
    pub fn from_squid(home: Network, rules: &str) -> io::Result<Self> {
        let mut restricted = Vec::new();
        for line in rules
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
        {
            let row = line
                .strip_prefix("acl restricted dst ")
                .ok_or_else(crate::invalid)?;
            for net in row.split_ascii_whitespace() {
                restricted.push(net.parse().map_err(|_| crate::invalid())?);
            }
        }
        if restricted.is_empty() {
            return Err(crate::invalid());
        }
        Ok(Self {
            home,
            mesh: Ipv4Net::new(Ipv4Addr::new(100, 64, 0, 0), 10).expect("mesh network"),
            restricted,
        })
    }
    pub fn home(&self, ip: IpAddr) -> bool {
        match ip {
            IpAddr::V4(v) => self.home.lan4.contains(&v) || self.mesh.contains(&v),
            IpAddr::V6(v) => self.home.lan6.contains(&v),
        }
    }
    pub fn public(&self, ip: IpAddr) -> bool {
        let routable = match ip {
            IpAddr::V4(_) => true,
            IpAddr::V6(v) => v.segments()[0] >> 13 == 1,
        };
        routable && !self.restricted.iter().any(|range| range.contains(&ip))
    }
}
