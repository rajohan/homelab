//! Adapt the native Codex loopback WebSocket to the private workspace broker.
//! Only the broker receives the run lease. WebSocket frames are relayed unchanged.
use base64::{Engine, engine::general_purpose::STANDARD};
use http_body_util::Empty;
use hyper::{
    Request, Response, StatusCode,
    body::{Bytes, Incoming},
    header::{self, HeaderMap, HeaderValue},
    upgrade::{OnUpgrade, Upgraded},
};
use hyper_util::rt::TokioIo;
use std::{convert::Infallible, io, sync::Arc, time::Duration};
use tokio::{
    net::{TcpListener, TcpStream, UnixStream},
    sync::oneshot,
    task::JoinSet,
};
use uuid::Uuid;

pub const BROKER: &str = "/run/mira-workspace/broker.sock";

struct Grants {
    local: HeaderValue,
    lease: HeaderValue,
    run: String,
}
impl Grants {
    fn new(run: Uuid, lease: Uuid, bearer: Uuid) -> Self {
        let auth =
            |id| HeaderValue::from_str(&format!("Bearer {id}")).expect("UUID header");
        Self {
            local: auth(bearer),
            lease: auth(lease),
            run: run.to_string(),
        }
    }
}

fn single<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a HeaderValue> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?;
    values.next().is_none().then_some(first)
}

type Body = Empty<Bytes>;
type Streams = (OnUpgrade, Upgraded);

async fn upgrade(
    mut request: Request<Incoming>,
    grants: &Grants,
    pipes: oneshot::Sender<Streams>,
) -> Result<Response<Body>, StatusCode> {
    if request.method() != hyper::Method::GET
        || request.uri().path_and_query().map(|p| p.as_str()) != Some("/exec")
    {
        return Err(StatusCode::NOT_FOUND);
    }
    let headers = request.headers();
    if single(headers, "authorization") != Some(&grants.local) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let key = single(headers, "sec-websocket-key").ok_or(StatusCode::BAD_REQUEST)?;
    if key.as_bytes().len() != 24
        || STANDARD
            .decode(key.as_bytes())
            .map_or(true, |v| v.len() != 16)
        || single(headers, "sec-websocket-version").map(HeaderValue::as_bytes)
            != Some(b"13")
        || !single(headers, "upgrade")
            .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"websocket"))
        || !headers
            .get_all(header::CONNECTION)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(','))
            .any(|s| s.trim().eq_ignore_ascii_case("upgrade"))
        || headers.contains_key(header::TRANSFER_ENCODING)
        || single(headers, "content-length").is_some_and(|v| v.as_bytes() != b"0")
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let forward = Request::get("/exec")
        .header(header::HOST, "localhost")
        .header(header::CONNECTION, "Upgrade")
        .header(header::UPGRADE, "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header("Sec-WebSocket-Key", key)
        .header(header::AUTHORIZATION, &grants.lease)
        .header("X-Mira-Run", &grants.run)
        .body(Empty::<Bytes>::new())
        .expect("static request");

    let bad = StatusCode::BAD_GATEWAY;
    let stream = UnixStream::connect(BROKER).await.map_err(|_| bad)?;
    let (mut client, conn) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .map_err(|_| bad)?;
    let mut driver = JoinSet::new();
    driver.spawn(conn.with_upgrades());
    let mut result = client.send_request(forward).await.map_err(|_| bad)?;
    if result.status() != StatusCode::SWITCHING_PROTOCOLS {
        return Err(
            if result.status().is_client_error() || result.status().is_server_error() {
                result.status()
            } else {
                bad
            },
        );
    }
    let accept = single(result.headers(), "sec-websocket-accept").ok_or(bad)?;
    if accept.as_bytes().len() != 28
        || STANDARD
            .decode(accept.as_bytes())
            .map_or(true, |v| v.len() != 20)
    {
        return Err(bad);
    }
    let response = Response::builder()
        .status(StatusCode::SWITCHING_PROTOCOLS)
        .header(header::CONNECTION, "Upgrade")
        .header(header::UPGRADE, "websocket")
        .header("Sec-WebSocket-Accept", accept)
        .body(Empty::new())
        .expect("static response");
    let upstream = hyper::upgrade::on(&mut result).await.map_err(|_| bad)?;
    pipes
        .send((hyper::upgrade::on(&mut request), upstream))
        .map_err(|_| bad)?;
    Ok(response)
}

async fn peer(socket: TcpStream, grants: Arc<Grants>) {
    let (tx, rx) = oneshot::channel();
    let once = std::sync::Mutex::new(Some(tx));
    let service = hyper::service::service_fn(move |request| {
        let tx = once.lock().expect("request sender").take();
        let grants = Arc::clone(&grants);
        async move {
            let result = match tx {
                Some(tx) => upgrade(request, &grants, tx).await,
                None => Err(StatusCode::BAD_REQUEST),
            };
            Ok::<_, Infallible>(result.unwrap_or_else(|status| {
                let mut r = Response::new(Empty::new());
                *r.status_mut() = status;
                r
            }))
        }
    });
    let accepted = tokio::time::timeout(Duration::from_secs(10), async {
        hyper::server::conn::http1::Builder::new()
            .keep_alive(false)
            .serve_connection(TokioIo::new(socket), service)
            .with_upgrades()
            .await
            .ok()?;
        let (local, broker) = rx.await.ok()?;
        Some((local.await.ok()?, broker))
    })
    .await;
    if let Ok(Some((local, broker))) = accepted {
        let _ = tokio::io::copy_bidirectional(
            &mut TokioIo::new(local),
            &mut TokioIo::new(broker),
        )
        .await;
    }
}

// Dropping the listener task drops the JoinSet and closes every active socket.
async fn serve(listener: TcpListener, grants: Grants) -> io::Result<()> {
    let grants = Arc::new(grants);
    let mut peers = JoinSet::new();
    loop {
        tokio::select! {
            next=listener.accept()=>{
                let (socket,_)=next?;
                if peers.len()<16 { peers.spawn(peer(socket,grants.clone())); }
            }
            _=peers.join_next(), if !peers.is_empty()=>{}
        }
    }
}

/// Loopback endpoint owned by one Codex process. Dropping it cancels the listener and its peers.
pub struct Route {
    listener: JoinSet<io::Result<()>>,
    port: u16,
    bearer: Uuid,
}
impl Route {
    pub async fn open(run: Uuid, lease: Uuid) -> io::Result<Self> {
        use std::os::unix::fs::FileTypeExt;
        if !std::fs::symlink_metadata(BROKER)?.file_type().is_socket() {
            return Err(io::Error::other("Private workspace socket unavailable."));
        }
        let socket = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
        let port = socket.local_addr()?.port();
        let bearer = Uuid::new_v4();
        let mut listener = JoinSet::new();
        listener.spawn(serve(socket, Grants::new(run, lease, bearer)));
        Ok(Self {
            listener,
            port,
            bearer,
        })
    }

    /// Only send this descriptor on the private app-server pipe.
    pub fn registration(&self, conversation: Uuid) -> serde_json::Value {
        serde_json::json!({
            "environmentId":format!("main-{conversation}"),
            "execServerUrl":format!("ws://127.0.0.1:{}/exec",self.port),
            "authBearerToken":self.bearer,
            "connectTimeoutMs":10000
        })
    }
}

pub fn serve_stdio() -> io::Result<()> {
    use std::io::{BufRead, Read, Write};
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Owner {
        run: Uuid,
        lease: Uuid,
    }
    let mut init = Vec::new();
    std::io::stdin()
        .lock()
        .take(256)
        .read_until(b'\n', &mut init)?;
    if !init.ends_with(b"\n") {
        return Err(io::Error::other("Missing workspace owner."));
    }
    let owner: Owner = serde_json::from_slice(&init)
        .map_err(|_| io::Error::other("Invalid workspace owner."))?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let mut route = Route::open(owner.run, owner.lease).await?;
        {
            let mut out = io::stdout().lock();
            writeln!(out, "{}", serde_json::json!({"port":route.port,"bearer":route.bearer}))?;
            out.flush()?;
        }
        let (drop_tx, drop_rx) = oneshot::channel();
        std::thread::spawn(move || {
            let _ = io::stdin().read(&mut [0]);
            let _ = drop_tx.send(());
        });
        tokio::select! {
            _=drop_rx=>Ok(()),
            result=route.listener.join_next()=>result.ok_or_else(||io::Error::other("Workspace route closed."))?.map_err(io::Error::other)?,
        }
    })
}
