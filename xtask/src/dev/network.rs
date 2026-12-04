use super::Result;
use axum::{
    Router,
    body::to_bytes,
    extract::Request,
    http::{StatusCode, header},
    routing::post,
};
use std::{
    collections::HashSet,
    io,
    net::{Ipv4Addr, SocketAddr},
};
use tokio::{
    io::copy_bidirectional,
    net::{TcpListener, TcpStream},
    task::JoinSet,
};

pub(super) type Listeners = JoinSet<io::Result<()>>;

pub(super) async fn mail(listeners: &mut Listeners) -> Result<String> {
    async fn deliver(req: Request) -> StatusCode {
        if req.headers().contains_key(header::ORIGIN)
            || req
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                != Some("application/json")
        {
            return StatusCode::NOT_FOUND;
        }
        let Ok(bytes) = to_bytes(req.into_body(), 16_384).await else {
            return StatusCode::PAYLOAD_TOO_LARGE;
        };
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            return StatusCode::BAD_REQUEST;
        };
        let Some(text) = value["text"].as_str() else {
            return StatusCode::BAD_REQUEST;
        };
        println!("DEVELOPMENT MAIL (not sent): {}", serde_json::json!(text));
        StatusCode::NO_CONTENT
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let address = listener.local_addr()?;
    listeners.spawn(async move {
        axum::serve(listener, Router::new().route("/", post(deliver))).await
    });
    Ok(format!("http://{address}"))
}

#[cfg(unix)]
fn interfaces() -> Result<Vec<(String, Ipv4Addr, Ipv4Addr)>> {
    Ok(nix::ifaddrs::getifaddrs()?
        .filter_map(|interface| {
            let address = interface.address?.as_sockaddr_in()?.ip();
            let mask = interface.netmask?.as_sockaddr_in()?.ip();
            Some((interface.interface_name, address, mask))
        })
        .collect())
}

#[cfg(windows)]
fn interfaces() -> Result<Vec<(String, Ipv4Addr, Ipv4Addr)>> {
    use std::process::Command;
    let mut query = Command::new("powershell.exe");
    query.args(["-NoProfile","-NonInteractive","-Command","ConvertTo-Json -Compress -InputObject @(Get-NetIPAddress -AddressFamily IPv4 | Select-Object InterfaceAlias,IPAddress,PrefixLength)"]);
    let rows: Vec<serde_json::Value> = serde_json::from_str(
        &super::process::private_output(query, "Local IPv4 interface discovery")?,
    )?;
    rows.iter()
        .map(|row| {
            let name = row["InterfaceAlias"]
                .as_str()
                .ok_or("Missing local interface name.")?;
            let address = row["IPAddress"]
                .as_str()
                .ok_or("Missing local IPv4 address.")?
                .parse()?;
            let prefix = row["PrefixLength"]
                .as_u64()
                .filter(|n| *n <= 32)
                .ok_or("Invalid IPv4 mask.")?;
            let mask = u32::MAX.checked_shl(32 - prefix as u32).unwrap_or(0);
            Ok((name.into(), address, Ipv4Addr::from(mask)))
        })
        .collect()
}

pub(super) async fn bridge(address: Ipv4Addr, listeners: &mut Listeners) -> Result<()> {
    let interfaces = interfaces()?;
    let (_,_,mask)=interfaces.iter().find(|(name,ip,_)| *ip==address && !ip.is_loopback() && !ip.is_unspecified() && (name=="docker0"||name.starts_with("br-")))
        .ok_or("Browser preview requires the local Docker bridge gateway, not a LAN or wildcard address.")?;
    let mask = u32::from(*mask);
    let subnet = u32::from(address) & mask;
    let local: HashSet<_> = interfaces.into_iter().map(|(_, ip, _)| ip).collect();
    let capacity = std::sync::Arc::new(tokio::sync::Semaphore::new(32));
    for port in [3100, 3101, 8400] {
        let listener = TcpListener::bind((address, port)).await?;
        let local = local.clone();
        let capacity = capacity.clone();
        listeners.spawn(async move {
            let mut connections=JoinSet::new();
            loop {
                tokio::select!{
                    next=listener.accept()=>{
                        let (mut client,peer)=next?;
                        let SocketAddr::V4(peer)=peer else{continue;};
                        if !local.contains(peer.ip()) && u32::from(*peer.ip())&mask!=subnet {continue;}
                        let Ok(permit)=capacity.clone().try_acquire_owned() else {continue;};
                        connections.spawn(async move {
                            let _permit=permit;
                            if let Ok(mut server)=TcpStream::connect((Ipv4Addr::LOCALHOST,port)).await {
                                let _=copy_bidirectional(&mut client,&mut server).await;
                            }
                        });
                    }
                    _=connections.join_next(), if !connections.is_empty()=>{}
                }
            }
        });
    }
    Ok(())
}
