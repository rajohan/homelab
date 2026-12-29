use crate::network::{self, Destinations, Network};
use hickory_resolver::{
    TokioResolver,
    config::{NameServerConfig, ResolveHosts, ResolverConfig},
    net::{DnsError, NetError, runtime::TokioRuntimeProvider},
    proto::{
        op::{Message, MessageType, OpCode, Query, ResponseCode},
        rr::{DNSClass, Name, RData, Record, RecordType},
    },
};
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    net::{IpAddr, Ipv4Addr},
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{net::UdpSocket, sync::Semaphore, time::timeout};

const MAX_PINS: usize = 8192;
const LOOKUP: Duration = Duration::from_secs(2);
// Longer than the maximum grant plus the proxy's address cache lifetime.
const PIN_TTL: Duration = Duration::from_secs(86700);

// A CDN may replace every address between lookups. Only a name that started
// entirely public may rotate, and it must stay public across both families.
enum Pin {
    Public,
    Fixed(HashSet<IpAddr>),
}

#[derive(Default)]
struct Pins(HashMap<Name, (Pin, Instant)>);
impl Pins {
    fn accept(
        &mut self,
        name: Name,
        addresses: &[IpAddr],
        dest: &Destinations,
        now: Instant,
    ) -> bool {
        let mut public = true;
        for &ip in addresses {
            if dest.home(ip) {
                public = false;
            } else if !dest.public(ip) {
                return false;
            }
        }
        if let Some((original, until)) = self.0.get_mut(&name)
            && now < *until
        {
            let accepted = match original {
                Pin::Public => public,
                Pin::Fixed(allowed) => addresses.iter().all(|ip| allowed.contains(ip)),
            };
            if !accepted {
                return false;
            }
            *until = now + PIN_TTL;
            return true;
        }
        if self.0.len() >= MAX_PINS {
            self.0.retain(|_, (_, until)| now < *until);
            if self.0.len() >= MAX_PINS {
                return false;
            }
        }
        let pin = if public {
            Pin::Public
        } else {
            Pin::Fixed(addresses.iter().copied().collect())
        };
        self.0.insert(name, (pin, now + PIN_TTL));
        true
    }
}
struct Resolver {
    upstream: TokioResolver,
    dest: Destinations,
    pins: Mutex<Pins>,
}
impl Resolver {
    fn new(server: NameServerConfig, dest: Destinations) -> io::Result<Self> {
        let config = ResolverConfig::from_name_servers(vec![server]);
        let mut builder =
            TokioResolver::builder_with_config(config, TokioRuntimeProvider::default());
        let opt = builder.options_mut();
        opt.timeout = LOOKUP;
        opt.attempts = 1;
        opt.cache_size = 0;
        opt.use_hosts_file = ResolveHosts::Never;
        opt.try_tcp_on_error = true;
        Ok(Self {
            upstream: builder.build().map_err(io::Error::other)?,
            dest,
            pins: Mutex::new(Pins::default()),
        })
    }
    async fn addresses(
        &self,
        name: &Name,
        kind: RecordType,
    ) -> Result<Vec<IpAddr>, ResponseCode> {
        match self.upstream.lookup(name.clone(), kind).await {
            Ok(reply) => Ok(reply
                .answers()
                .iter()
                .filter(|r| r.data.record_type() == kind)
                .filter_map(|r| r.data.ip_addr())
                .collect()),
            Err(e) if e.is_nx_domain() => Err(ResponseCode::NXDomain),
            Err(NetError::Dns(DnsError::NoRecordsFound(n)))
                if n.response_code == ResponseCode::NoError =>
            {
                Ok(vec![])
            }
            Err(_) => Err(ResponseCode::ServFail),
        }
    }
    async fn records(&self, q: &Query) -> Result<Vec<Record>, ResponseCode> {
        if q.query_class != DNSClass::IN
            || !matches!(q.query_type, RecordType::A | RecordType::AAAA)
        {
            return Err(ResponseCode::Refused);
        }
        let name = q.name.to_lowercase();
        let (v4, v6) = timeout(LOOKUP, async {
            tokio::try_join!(
                self.addresses(&name, RecordType::A),
                self.addresses(&name, RecordType::AAAA)
            )
        })
        .await
        .map_err(|_| ResponseCode::ServFail)??;
        let addresses: Vec<_> = v4.into_iter().chain(v6).collect();
        if addresses.is_empty() {
            return Ok(vec![]);
        }
        if !self
            .pins
            .lock()
            .map_err(|_| ResponseCode::ServFail)?
            .accept(name, &addresses, &self.dest, Instant::now())
        {
            return Err(ResponseCode::Refused);
        }
        Ok(addresses
            .into_iter()
            .filter(|ip| ip.is_ipv4() == (q.query_type == RecordType::A))
            .take(6)
            .map(|ip| Record::from_rdata(q.name.clone(), 5, RData::from(ip)))
            .collect())
    }
    async fn reply(&self, query: Message) -> Option<Vec<u8>> {
        if query.metadata.message_type != MessageType::Query
            || query.metadata.op_code != OpCode::Query
        {
            return None;
        }
        let [q] = query.queries.as_slice() else {
            return None;
        };
        let mut msg = Message::response(query.metadata.id, OpCode::Query);
        msg.metadata.recursion_desired = query.metadata.recursion_desired;
        msg.queries.push(q.clone());
        match self.records(q).await {
            Ok(records) => msg.answers = records,
            Err(code) => msg.metadata.response_code = code,
        }
        msg.to_vec().ok().filter(|b| b.len() <= 512)
    }
}

pub(crate) async fn serve(config: Network) -> io::Result<()> {
    let policy = Destinations::from_squid(
        config,
        &fs::read_to_string("/etc/mira-net/restricted.conf")?,
    )?;
    let resolver = Arc::new(Resolver::new(
        NameServerConfig::udp_and_tcp(config.resolver.into()),
        policy,
    )?);
    let socket = Arc::new(UdpSocket::bind((Ipv4Addr::LOCALHOST, 53)).await?);
    network::write(
        Path::new("/tmp/mira-dns.pid"),
        &std::process::id().to_string(),
    )?;
    let permits = Arc::new(Semaphore::new(32));
    let mut buf = [0_u8; 4097];
    loop {
        let (n, client) = socket.recv_from(&mut buf).await?;
        if !client.ip().is_loopback() || n > 4096 {
            continue;
        }
        let Ok(permit) = permits.clone().try_acquire_owned() else {
            continue;
        };
        let Ok(query) = Message::from_vec(&buf[..n]) else {
            continue;
        };
        let resolver = Arc::clone(&resolver);
        let socket = Arc::clone(&socket);
        tokio::spawn(async move {
            let _permit = permit;
            if let Some(bytes) = resolver.reply(query).await {
                let _ = socket.send_to(&bytes, client).await;
            }
        });
    }
}
