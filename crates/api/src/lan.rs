//! LAN mode for Lite: one PC is the school server, the others connect to it.
//!
//! - The server serves the same router over TLS on the local network with a **self-signed
//!   certificate** it generates once (`tls/` in the data directory). Its SHA-256 fingerprint is
//!   shown on the server and confirmed by each client on first connect (pinning): afterwards a
//!   client refuses any other certificate.
//! - A client runs a **loopback proxy**: the UI keeps talking to `127.0.0.1`, and the proxy
//!   forwards every request to the server over TLS with the pinned fingerprint. No browser
//!   trust store is involved.
//! - **Discovery**: the server answers UDP broadcasts on [`DISCOVERY_PORT`] with its name,
//!   port and fingerprint; a client can also type the address by hand.
//!
//! Logins and permissions are the API's own: each user signs in with their account on their PC
//! and the backend enforces every permission, exactly as in standalone mode.

use crate::{router, AppState};
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{
    header, HeaderMap, HeaderName, HeaderValue, Method, Request, Response, StatusCode,
};
use axum::Router;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::WebPkiSupportedAlgorithms;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::UdpSocket;

/// UDP port the server answers discovery requests on.
pub const DISCOVERY_PORT: u16 = 47121;
/// Default TLS port for the school server.
pub const DEFAULT_PORT: u16 = 8471;
const DISCOVER_REQUEST: &[u8] = b"MADRASA_DISCOVER v1";
/// Request bodies larger than this are refused by the proxy (imports are capped at 30 MB).
const MAX_BODY: usize = 48 * 1024 * 1024;

/// The school server closes a connection on which nothing has been asked for this long
/// (ADR 0013). Until v0.6.1 it never did: a client PC that lost power or its network cable
/// left its connections open on the server for good. Longer than any Madrasa client keeps
/// an unused connection (90 s up to v0.6.1, [`POOL_IDLE`] since), so the server never
/// closes one a client is about to use.
pub const KEEP_ALIVE: Duration = Duration::from_secs(120);

/// A client PC stops reusing a connection to the school server that it has not used for
/// this long, and opens a new one instead (ADR 0013). Well below [`KEEP_ALIVE`]: the
/// client always lets go first, so a request is never written into a connection the server
/// is closing at that moment. It also bounds how long a connection that died unseen (the
/// server PC lost power, a cable was pulled) can still be picked up.
pub const POOL_IDLE: Duration = Duration::from_secs(20);

// The client lets go of a connection long before the server does.
const _: () = assert!(POOL_IDLE.as_secs() * 2 <= KEEP_ALIVE.as_secs());

/// Install the `ring` crypto provider once (sqlx uses ring too). Safe to call repeatedly.
pub fn init() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

// ---- certificate --------------------------------------------------------------------------

/// The server's self-signed certificate and key (DER).
#[derive(Clone)]
pub struct Identity {
    pub cert_der: Vec<u8>,
    pub key_der: Vec<u8>,
    /// SHA-256 of the certificate, `AB:CD:…`, as shown to users.
    pub fingerprint: String,
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Identity")
            .field("fingerprint", &self.fingerprint)
            .finish()
    }
}

/// `AB:CD:…` SHA-256 of a DER certificate.
pub fn fingerprint_of(cert_der: &[u8]) -> String {
    let digest = Sha256::digest(cert_der);
    digest
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// Compare two fingerprints as users type them (case, separators and spaces do not matter).
pub fn same_fingerprint(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        s.chars()
            .filter(|c| c.is_ascii_hexdigit())
            .map(|c| c.to_ascii_uppercase())
            .collect::<String>()
    };
    let (a, b) = (norm(a), norm(b));
    !a.is_empty() && a == b
}

/// Load the certificate from `<dir>/tls/`, or create a self-signed one valid for the host
/// name and the usual LAN addresses and save it there (user-only permissions on Unix).
pub fn load_or_create_identity(dir: &Path) -> anyhow::Result<Identity> {
    let tls = dir.join("tls");
    let cert_path = tls.join("cert.der");
    let key_path = tls.join("key.der");
    if cert_path.exists() && key_path.exists() {
        let cert_der = std::fs::read(&cert_path)?;
        let key_der = std::fs::read(&key_path)?;
        return Ok(Identity {
            fingerprint: fingerprint_of(&cert_der),
            cert_der,
            key_der,
        });
    }
    crate::private::create_private_dir(&tls)?;
    let mut names = vec!["madrasa-server".to_string(), "localhost".to_string()];
    if let Ok(h) = hostname::get() {
        if let Some(h) = h.to_str() {
            names.push(h.to_string());
        }
    }
    for ip in local_addresses() {
        names.push(ip.to_string());
    }
    let certified = rcgen::generate_simple_self_signed(names)?;
    let cert_der = certified.cert.der().to_vec();
    let key_der = certified.key_pair.serialize_der();
    write_private(&cert_path, &cert_der)?;
    write_private(&key_path, &key_der)?;
    Ok(Identity {
        fingerprint: fingerprint_of(&cert_der),
        cert_der,
        key_der,
    })
}

pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    crate::private::write_private(path, bytes)
}

/// The PC's LAN addresses (best effort): the address used to reach the network, plus any
/// others the OS reports, without loopback.
pub fn local_addresses() -> Vec<IpAddr> {
    let mut out = Vec::new();
    if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("10.254.254.254:1").is_ok() {
            if let Ok(a) = sock.local_addr() {
                if !a.ip().is_loopback() && !a.ip().is_unspecified() {
                    out.push(a.ip());
                }
            }
        }
    }
    out
}

// ---- TLS server ---------------------------------------------------------------------------

/// Serve the API over TLS on `addr` (port 0 for any) and return the bound address plus the
/// server future, which ends after `shutdown` resolves (connections get five seconds).
pub async fn serve_tls(
    addr: SocketAddr,
    state: AppState,
    identity: &Identity,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> anyhow::Result<(SocketAddr, impl Future<Output = std::io::Result<()>>)> {
    serve_router_tls(addr, router(state), identity, shutdown, KEEP_ALIVE).await
}

/// [`serve_tls`] for any router and keep-alive (the tests use short ones).
pub async fn serve_router_tls(
    addr: SocketAddr,
    app: Router,
    identity: &Identity,
    shutdown: impl Future<Output = ()> + Send + 'static,
    keep_alive: Duration,
) -> anyhow::Result<(SocketAddr, impl Future<Output = std::io::Result<()>>)> {
    init();
    let config = axum_server::tls_rustls::RustlsConfig::from_der(
        vec![identity.cert_der.clone()],
        identity.key_der.clone(),
    )
    .await?;
    let handle = axum_server::Handle::new();
    let mut server = axum_server::bind_rustls(addr, config).handle(handle.clone());
    // The keep-alive: how long a connection may wait for its next request (and how long a
    // request's first lines may take to arrive). Without a timer the HTTP library keeps no
    // such time and an idle connection stays open for ever.
    server
        .http_builder()
        .http1()
        .timer(hyper_util::rt::TokioTimer::new())
        .header_read_timeout(keep_alive);
    let server = server.serve(app.into_make_service_with_connect_info::<SocketAddr>());
    let server = tokio::spawn(server);
    let local = handle
        .listening()
        .await
        .ok_or_else(|| anyhow::anyhow!("TLS listener did not start on {addr}"))?;
    tokio::spawn(async move {
        shutdown.await;
        handle.graceful_shutdown(Some(Duration::from_secs(5)));
    });
    let fut = async move {
        match server.await {
            Ok(r) => r,
            Err(e) => Err(std::io::Error::other(e)),
        }
    };
    Ok((local, fut))
}

// ---- pinned client ------------------------------------------------------------------------

/// Records the fingerprint it saw and, when one is expected, refuses any other certificate.
#[derive(Debug)]
pub struct PinnedVerifier {
    expected: Option<String>,
    seen: Mutex<Option<String>>,
    algorithms: WebPkiSupportedAlgorithms,
}

impl PinnedVerifier {
    pub fn new(expected: Option<&str>) -> Arc<Self> {
        Arc::new(Self {
            expected: expected.map(str::to_owned),
            seen: Mutex::new(None),
            algorithms: rustls::crypto::ring::default_provider().signature_verification_algorithms,
        })
    }
    /// The server certificate's fingerprint from the last handshake.
    pub fn seen(&self) -> Option<String> {
        self.seen.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl ServerCertVerifier for PinnedVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let fp = fingerprint_of(end_entity.as_ref());
        *self.seen.lock().unwrap_or_else(|e| e.into_inner()) = Some(fp.clone());
        match &self.expected {
            Some(expected) if !same_fingerprint(expected, &fp) => Err(rustls::Error::General(
                "the server's certificate does not match the pinned fingerprint".into(),
            )),
            _ => Ok(ServerCertVerified::assertion()),
        }
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.algorithms)
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

/// How patient a client PC is with the school server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientTiming {
    /// To make a connection. On a school network one is made in milliseconds; three seconds
    /// is ample, and a change made in the moment the server drops is queued that much sooner.
    pub connect: Duration,
    /// For the whole answer to one request.
    pub answer: Duration,
    /// How long an unused connection is kept for the next request ([`POOL_IDLE`]).
    pub pool_idle: Duration,
}

impl Default for ClientTiming {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(3),
            answer: Duration::from_secs(120),
            pool_idle: POOL_IDLE,
        }
    }
}

/// An HTTPS client that only talks to the server with this fingerprint (`None`: any server,
/// recording what it saw, for the first-connect probe).
pub fn pinned_client(
    expected: Option<&str>,
) -> anyhow::Result<(reqwest::Client, Arc<PinnedVerifier>)> {
    pinned_client_with(expected, ClientTiming::default())
}

/// [`pinned_client`] with its own timing (the tests use short ones).
pub fn pinned_client_with(
    expected: Option<&str>,
    timing: ClientTiming,
) -> anyhow::Result<(reqwest::Client, Arc<PinnedVerifier>)> {
    init();
    let verifier = PinnedVerifier::new(expected);
    let tls = rustls::ClientConfig::builder()
        .dangerous()
        .with_custom_certificate_verifier(verifier.clone())
        .with_no_client_auth();
    let client = reqwest::Client::builder()
        .use_preconfigured_tls(tls)
        .connect_timeout(timing.connect)
        .timeout(timing.answer)
        .pool_idle_timeout(timing.pool_idle)
        .build()?;
    Ok((client, verifier))
}

/// What a client learns about a server before trusting it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Probe {
    pub url: String,
    pub fingerprint: String,
    pub version: String,
    pub needs_setup: bool,
}

/// Connect to `url` (`https://host:port`), accept whatever certificate it presents once, and
/// report its fingerprint and version so the user can compare them with the server's screen.
pub async fn probe(url: &str) -> anyhow::Result<Probe> {
    let base = normalise_url(url)?;
    let (client, verifier) = pinned_client(None)?;
    let features: serde_json::Value = client
        .get(format!("{base}/api/v1/system/features"))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let status: serde_json::Value = client
        .get(format!("{base}/api/v1/setup/status"))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let fingerprint = verifier
        .seen()
        .ok_or_else(|| anyhow::anyhow!("no certificate seen"))?;
    Ok(Probe {
        url: base,
        fingerprint,
        version: features["version"].as_str().unwrap_or("").to_string(),
        needs_setup: status["needs_setup"].as_bool().unwrap_or(false),
    })
}

/// `host`, `host:port` or `https://host:port` → `https://host:port` (default port).
pub fn normalise_url(input: &str) -> anyhow::Result<String> {
    let s = input.trim().trim_end_matches('/');
    if s.is_empty() {
        anyhow::bail!("Enter the server address");
    }
    let s = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
        .unwrap_or(s);
    let (host, port) = match s.rsplit_once(':') {
        Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) && !h.contains(':') => {
            (h.to_string(), p.parse::<u16>()?)
        }
        _ => (s.to_string(), DEFAULT_PORT),
    };
    if host.is_empty() {
        anyhow::bail!("Enter the server address");
    }
    Ok(format!("https://{host}:{port}"))
}

// ---- loopback proxy -----------------------------------------------------------------------

#[derive(Clone)]
struct ProxyState {
    upstream: String,
    client: reqwest::Client,
    outbox: Option<Arc<crate::outbox::Outbox>>,
}

/// Serve a plain-HTTP proxy on `bind` (loopback) that forwards every request to `upstream`
/// over TLS, trusting only the certificate with `fingerprint`. With `outbox_dir` the proxy
/// keeps working while the server is out of reach (ADR 0009, [`crate::outbox`]).
pub async fn serve_proxy(
    bind: SocketAddr,
    upstream: &str,
    fingerprint: &str,
    outbox_dir: Option<&Path>,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> anyhow::Result<(SocketAddr, impl Future<Output = std::io::Result<()>>)> {
    serve_proxy_with(
        bind,
        upstream,
        fingerprint,
        outbox_dir,
        shutdown,
        ClientTiming::default(),
    )
    .await
}

/// [`serve_proxy`] with its own timing towards the server (the tests use short ones).
pub async fn serve_proxy_with(
    bind: SocketAddr,
    upstream: &str,
    fingerprint: &str,
    outbox_dir: Option<&Path>,
    shutdown: impl Future<Output = ()> + Send + 'static,
    timing: ClientTiming,
) -> anyhow::Result<(SocketAddr, impl Future<Output = std::io::Result<()>>)> {
    let (client, _) = pinned_client_with(Some(fingerprint), timing)?;
    let upstream = normalise_url(upstream)?;
    let outbox = match outbox_dir {
        Some(dir) => {
            let o = crate::outbox::Outbox::open(dir)?;
            o.spawn_sender(client.clone(), upstream.clone());
            Some(o)
        }
        None => None,
    };
    let state = ProxyState {
        upstream,
        client,
        outbox,
    };
    let app = Router::new().fallback(forward).with_state(state);
    let app = app.into_make_service_with_connect_info::<SocketAddr>();
    let listener = tokio::net::TcpListener::bind(bind).await?;
    let local = listener.local_addr()?;
    let fut = axum::serve(listener, app).with_graceful_shutdown(shutdown);
    Ok((local, async move { fut.await }))
}

const HOP_BY_HOP: &[HeaderName] = &[
    header::CONNECTION,
    header::TRANSFER_ENCODING,
    header::UPGRADE,
    header::HOST,
    header::CONTENT_LENGTH,
];

async fn forward(State(p): State<ProxyState>, req: Request<Body>) -> Response<Body> {
    let (parts, body) = req.into_parts();
    let path = parts
        .uri
        .path_and_query()
        .map(|pq| pq.as_str().to_string())
        .unwrap_or_else(|| "/".into());
    let bytes = match axum::body::to_bytes(body, MAX_BODY).await {
        Ok(b) => b,
        Err(_) => return proxy_error(StatusCode::PAYLOAD_TOO_LARGE, "The request is too large."),
    };
    let Some(outbox) = p.outbox.clone() else {
        return match send_upstream(&p, &parts.method, &path, &parts.headers, bytes, None).await {
            crate::outbox::Upstream::Answered {
                status,
                headers,
                body,
            } => {
                let mut out = Response::builder().status(status);
                for (name, value) in headers.iter() {
                    out = out.header(name, value);
                }
                out.body(Body::from(body)).unwrap_or_default()
            }
            crate::outbox::Upstream::NotSent(m) | crate::outbox::Upstream::Lost(m) => {
                proxy_error(StatusCode::BAD_GATEWAY, &m)
            }
        };
    };
    if path.starts_with(crate::outbox::LOCAL_PREFIX) {
        return crate::outbox::local(&outbox, &parts.method, &path, &bytes).await;
    }
    if parts.method == Method::OPTIONS {
        return crate::outbox::preflight(&parts.headers);
    }
    // A PC that is ahead of its school server is refused here, whatever it asks for: no
    // request goes to the server and nothing is put in the line (ADR 0015 §4).
    if let crate::outbox::Order::Ahead { server } = outbox.order().await {
        return crate::outbox::ahead_response(&server);
    }
    let method = parts.method.clone();
    let headers = parts.headers.clone();
    let send_bytes = bytes.clone();
    crate::outbox::handle(
        &outbox,
        method.clone(),
        path.clone(),
        &headers,
        bytes,
        |key| {
            let p = p.clone();
            let headers = headers.clone();
            let outbox = Arc::clone(&outbox);
            async move {
                if let Some(refused) = before_sending(&p, &outbox).await {
                    return refused;
                }
                send_upstream(&p, &method, &path, &headers, send_bytes, key).await
            }
        },
    )
    .await
}

/// The last look before a request leaves this PC: the school server must have said which
/// version it runs since the link was last lost, and this PC must not be ahead of it.
/// `None`: send it.
async fn before_sending(
    p: &ProxyState,
    outbox: &Arc<crate::outbox::Outbox>,
) -> Option<crate::outbox::Upstream> {
    use crate::outbox::{Order, Upstream};
    if outbox.order().await == Order::Unknown && !outbox.learn(&p.client, &p.upstream).await {
        return Some(Upstream::NotSent(
            "The school server could not be reached: it did not answer when asked which \
             version it runs."
                .into(),
        ));
    }
    match outbox.order().await {
        Order::Ahead { server } => {
            let (parts, body) = crate::outbox::ahead_response(&server).into_parts();
            let body = axum::body::to_bytes(body, MAX_BODY)
                .await
                .unwrap_or_default();
            Some(Upstream::Answered {
                status: parts.status,
                headers: parts.headers,
                body,
            })
        }
        _ => None,
    }
}

/// Did this failed request never leave this PC? Then sending it again cannot do anything
/// twice, whatever the request is.
///
/// These failures are certain to come before the request: no connection could be made, or
/// not in time (the TLS handshake included), and a connection that turned out to be closed
/// when the request was handed to it (the HTTP library gives such a request back unsent and
/// calls it "canceled"). Anything later (a connection that broke while the request was
/// being written or the answer awaited) is not: the server may have acted on it.
fn never_sent(e: &reqwest::Error) -> bool {
    if e.is_connect() {
        return true;
    }
    let mut source = std::error::Error::source(e);
    while let Some(s) = source {
        if s.downcast_ref::<hyper::Error>()
            .is_some_and(hyper::Error::is_canceled)
        {
            return true;
        }
        source = s.source();
    }
    false
}

/// An error with what lies behind it ("error sending request" alone says nothing): for the
/// details of a refusal and for the log. Holds addresses, never a secret.
fn with_causes(e: &reqwest::Error) -> String {
    let mut text = e.to_string();
    let mut source = std::error::Error::source(e);
    while let Some(s) = source {
        let cause = s.to_string();
        if !text.contains(&cause) {
            text.push_str(": ");
            text.push_str(&cause);
        }
        source = s.source();
    }
    text
}

/// Send one request to the school server; `key` becomes its `Idempotency-Key`.
///
/// A request that failed before it left this PC is sent once more, at once: on a new
/// connection it usually goes through, and since nothing was sent this is safe for every
/// kind of request (ADR 0013). That includes a connection that took too long to make: a
/// busy server can be slow to take one for a moment, and the second attempt finds it there.
/// When the server really is gone this doubles one wait (three seconds become six) for the
/// requests of that moment only: the heartbeat then knows, and changes go straight to the
/// queue.
async fn send_upstream(
    p: &ProxyState,
    method: &Method,
    path: &str,
    headers: &HeaderMap,
    body: Bytes,
    key: Option<uuid::Uuid>,
) -> crate::outbox::Upstream {
    use crate::outbox::Upstream;
    let request = || {
        let mut rb = p
            .client
            .request(method.clone(), format!("{}{}", p.upstream, path))
            .body(body.clone());
        for (name, value) in headers.iter() {
            if !HOP_BY_HOP.contains(name) {
                rb = rb.header(name.clone(), value.clone());
            }
        }
        if let Some(key) = key {
            rb = rb.header(crate::offline::idempotency::HEADER, key.to_string());
        }
        rb
    };
    let sent = match request().send().await {
        Err(first) if never_sent(&first) => {
            let second = request().send().await;
            if second.is_ok() {
                // Rare and worth knowing about: the server was there, the first attempt
                // still did not reach it.
                tracing::info!(
                    "a request to the school server went through at the second attempt; the first failed before it was sent: {}",
                    with_causes(&first)
                );
            }
            second
        }
        other => other,
    };
    match sent {
        Ok(resp) => {
            let status = resp.status();
            let mut out = HeaderMap::new();
            for (name, value) in resp.headers().iter() {
                if !HOP_BY_HOP.contains(name) {
                    out.append(name.clone(), value.clone());
                }
            }
            match resp.bytes().await {
                Ok(b) => Upstream::Answered {
                    status,
                    headers: out,
                    body: b,
                },
                Err(e) => Upstream::Lost(with_causes(&e)),
            }
        }
        Err(e) => {
            let why = with_causes(&e);
            if why.contains("pinned fingerprint") {
                return Upstream::Answered {
                    status: StatusCode::BAD_GATEWAY,
                    headers: HeaderMap::new(),
                    body: Bytes::from(
                        serde_json::json!({ "error": { "code": "server_unreachable", "message": "The school server's certificate has changed. Ask the administrator for the new fingerprint and connect again." } })
                            .to_string(),
                    ),
                };
            }
            // The whole chain of causes goes into the refusal's details: the long-run test of
            // December 2026 saw a server that was up refuse 16 of 1.8 million requests and
            // "error sending request" was all it had to go on.
            tracing::debug!("a request to the school server failed: {why}");
            if never_sent(&e) {
                Upstream::NotSent(format!("The school server could not be reached: {why}"))
            } else {
                Upstream::Lost(format!("The school server stopped answering: {why}"))
            }
        }
    }
}

fn proxy_error(status: StatusCode, message: &str) -> Response<Body> {
    let body = serde_json::json!({ "error": { "code": "server_unreachable", "message": message } });
    Response::builder()
        .status(status)
        .header(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        )
        .body(Body::from(Bytes::from(body.to_string())))
        .unwrap_or_default()
}

// ---- discovery ----------------------------------------------------------------------------

/// What a server announces on the LAN.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ServerInfo {
    pub name: String,
    pub version: String,
    pub port: u16,
    pub fingerprint: String,
}

/// A server a client found, with the address it answered from.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Found {
    pub host: String,
    pub url: String,
    pub info: ServerInfo,
}

/// Answer discovery requests on `bind` (normally `0.0.0.0:47121`). Returns the bound address.
pub async fn spawn_beacon(bind: SocketAddr, info: ServerInfo) -> anyhow::Result<SocketAddr> {
    let socket = UdpSocket::bind(bind).await?;
    let local = socket.local_addr()?;
    let reply = serde_json::to_vec(&info)?;
    tokio::spawn(async move {
        let mut buf = [0u8; 512];
        loop {
            match socket.recv_from(&mut buf).await {
                Ok((n, from)) if buf[..n].starts_with(DISCOVER_REQUEST) => {
                    let _ = socket.send_to(&reply, from).await;
                }
                Ok(_) => {}
                Err(e) => {
                    tracing::warn!(error = %e, "discovery beacon stopped");
                    break;
                }
            }
        }
    });
    Ok(local)
}

/// Ask the LAN (broadcast) and this PC for Madrasa servers and collect answers for `timeout`.
pub async fn discover(timeout: Duration) -> Vec<Found> {
    let targets = [
        SocketAddr::new(IpAddr::V4(Ipv4Addr::BROADCAST), DISCOVERY_PORT),
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), DISCOVERY_PORT),
    ];
    discover_at(&targets, timeout).await
}

/// [`discover`] against given addresses (tests use a loopback beacon on any port).
pub async fn discover_at(targets: &[SocketAddr], timeout: Duration) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    let Ok(socket) = UdpSocket::bind("0.0.0.0:0").await else {
        return found;
    };
    let _ = socket.set_broadcast(true);
    for t in targets {
        let _ = socket.send_to(DISCOVER_REQUEST, t).await;
    }
    let deadline = tokio::time::Instant::now() + timeout;
    let mut buf = [0u8; 2048];
    loop {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        if left.is_zero() {
            break;
        }
        match tokio::time::timeout(left, socket.recv_from(&mut buf)).await {
            Ok(Ok((n, from))) => {
                if let Ok(info) = serde_json::from_slice::<ServerInfo>(&buf[..n]) {
                    let host = from.ip().to_string();
                    let url = format!("https://{host}:{}", info.port);
                    if !found.iter().any(|f| f.url == url) {
                        found.push(Found { host, url, info });
                    }
                }
            }
            _ => break,
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprints_format_and_compare_loosely() {
        let fp = fingerprint_of(b"hello");
        assert_eq!(fp.len(), 32 * 3 - 1);
        assert!(fp.starts_with("2C:F2:4D"));
        assert!(same_fingerprint(&fp, &fp.to_lowercase().replace(':', " ")));
        assert!(!same_fingerprint(&fp, "00:11"));
        assert!(!same_fingerprint("", ""));
    }

    #[test]
    fn addresses_normalise_to_https_with_the_default_port() {
        assert_eq!(
            normalise_url("192.168.1.10").unwrap(),
            "https://192.168.1.10:8471"
        );
        assert_eq!(
            normalise_url(" office-pc:9000/ ").unwrap(),
            "https://office-pc:9000"
        );
        assert_eq!(
            normalise_url("http://192.168.1.10:8471").unwrap(),
            "https://192.168.1.10:8471"
        );
        assert!(normalise_url("").is_err());
    }

    #[test]
    fn identity_is_created_once_and_reloaded() {
        let dir = std::env::temp_dir().join(format!("madrasa-tls-{}", uuid::Uuid::now_v7()));
        let a = load_or_create_identity(&dir).unwrap();
        let b = load_or_create_identity(&dir).unwrap();
        assert_eq!(a.fingerprint, b.fingerprint);
        assert_eq!(a.cert_der, b.cert_der);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn beacon_answers_discovery_requests() {
        let info = ServerInfo {
            name: "Office PC".into(),
            version: "0.1.3".into(),
            port: 8471,
            fingerprint: "AA:BB".into(),
        };
        let addr = spawn_beacon("127.0.0.1:0".parse().unwrap(), info.clone())
            .await
            .unwrap();
        let found = discover_at(&[addr], Duration::from_millis(500)).await;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].info, info);
        assert_eq!(found[0].url, "https://127.0.0.1:8471");
    }
}

/// Connections between a client PC and the school server that go wrong (ADR 0013).
///
/// What stands between the two here is a *wire*: a plain forwarder of the (encrypted) bytes
/// that the test can break the way a network breaks. The school server is a TLS listener
/// with the real certificate handling and one route; the client is the real proxy.
#[cfg(test)]
mod connection_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::net::{TcpListener, TcpStream};
    use tokio::sync::watch;

    /// Take one from a count unless it is at zero; whether one was taken.
    fn take_one(count: &AtomicUsize) -> bool {
        let mut seen = count.load(Ordering::SeqCst);
        while seen > 0 {
            match count.compare_exchange(seen, seen - 1, Ordering::SeqCst, Ordering::SeqCst) {
                Ok(_) => return true,
                Err(now) => seen = now,
            }
        }
        false
    }

    /// What reqwest's own default was, and so what Madrasa's clients did until v0.6.1.
    const OLD_POOL_IDLE: Duration = Duration::from_secs(90);

    struct Wire {
        addr: SocketAddr,
        /// Connections a client made to the wire so far.
        accepted: Arc<AtomicUsize>,
        /// How many of the next connections are dropped the moment they are made.
        drop_next: Arc<AtomicUsize>,
        /// How many of the next connections are taken and then left hanging: nothing is
        /// passed on, so the handshake with the server never finishes (a server too busy to
        /// answer for a moment).
        stall_next: Arc<AtomicUsize>,
        dark: watch::Sender<u64>,
    }

    impl Wire {
        /// Every connection made so far dies **unseen**: nothing is forwarded any more and
        /// the client is not told (no close reaches it). What a client PC is left with when
        /// the server PC loses power, a cable is pulled or a switch forgets the connection.
        fn go_dark(&self) {
            self.dark.send_modify(|n| *n += 1);
        }
        fn connections(&self) -> usize {
            self.accepted.load(Ordering::SeqCst)
        }
    }

    async fn wire(upstream: SocketAddr) -> Wire {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let accepted = Arc::new(AtomicUsize::new(0));
        let drop_next = Arc::new(AtomicUsize::new(0));
        let stall_next = Arc::new(AtomicUsize::new(0));
        let (dark, _) = watch::channel(0u64);
        let (count, dropping, darkness) = (accepted.clone(), drop_next.clone(), dark.clone());
        let stalling = stall_next.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut client, _)) = listener.accept().await else {
                    return;
                };
                count.fetch_add(1, Ordering::SeqCst);
                if take_one(&dropping) {
                    // Closed before a single byte: the client's connection attempt fails.
                    drop(client);
                    continue;
                }
                if take_one(&stalling) {
                    tokio::spawn(async move {
                        let _held = client;
                        std::future::pending::<()>().await;
                    });
                    continue;
                }
                let mut went_dark = darkness.subscribe();
                tokio::spawn(async move {
                    let Ok(mut server) = TcpStream::connect(upstream).await else {
                        return;
                    };
                    tokio::select! {
                        _ = tokio::io::copy_bidirectional(&mut client, &mut server) => {}
                        _ = went_dark.changed() => {
                            // The server's end is gone; the client's end stays open and
                            // silent, so the client believes the connection is still good.
                            drop(server);
                            std::future::pending::<()>().await;
                        }
                    }
                });
            }
        });
        Wire {
            addr,
            accepted,
            drop_next,
            stall_next,
            dark,
        }
    }

    struct Setup {
        wire: Wire,
        /// The client PC's proxy: what the app talks to.
        proxy: String,
        /// Requests the school server answered.
        answered: Arc<AtomicUsize>,
        _dir: std::path::PathBuf,
    }

    /// A school server (signing in is its only route), a wire to it, and a client's proxy.
    async fn setup(keep_alive: Duration, timing: ClientTiming) -> Setup {
        let dir = std::env::temp_dir().join(format!("madrasa-wire-{}", uuid::Uuid::now_v7()));
        let identity = load_or_create_identity(&dir).unwrap();
        let answered = Arc::new(AtomicUsize::new(0));
        let count = answered.clone();
        let app = Router::new().route(
            "/api/v1/auth/login",
            axum::routing::post(move || {
                let count = count.clone();
                async move {
                    count.fetch_add(1, Ordering::SeqCst);
                    axum::Json(serde_json::json!({ "token": "t" }))
                }
            }),
        );
        let (server, serving) = serve_router_tls(
            "127.0.0.1:0".parse().unwrap(),
            app,
            &identity,
            std::future::pending(),
            keep_alive,
        )
        .await
        .unwrap();
        tokio::spawn(serving);
        let wire = wire(server).await;
        let (proxy, forwarding) = serve_proxy_with(
            "127.0.0.1:0".parse().unwrap(),
            &format!("https://{}", wire.addr),
            &identity.fingerprint,
            None,
            std::future::pending(),
            timing,
        )
        .await
        .unwrap();
        tokio::spawn(forwarding);
        Setup {
            wire,
            proxy: format!("http://{proxy}"),
            answered,
            _dir: dir,
        }
    }

    /// Sign in through the client's proxy: the status, the answer and how long it took.
    async fn sign_in(s: &Setup) -> (StatusCode, String, Duration) {
        let started = std::time::Instant::now();
        let res = reqwest::Client::new()
            .post(format!("{}/api/v1/auth/login", s.proxy))
            .json(&serde_json::json!({ "username": "u", "password": "p" }))
            .send()
            .await
            .unwrap();
        let status = res.status();
        (status, res.text().await.unwrap(), started.elapsed())
    }

    fn timing(pool_idle: Duration) -> ClientTiming {
        ClientTiming {
            // Half a second stands in for the three a client gives a connection.
            connect: Duration::from_millis(500),
            // Two seconds stand in for the two minutes a client waits for an answer.
            answer: Duration::from_secs(2),
            pool_idle,
        }
    }

    /// The fault: a connection kept for later has died without the client knowing. With the
    /// old idle time (90 s) the client uses it again; the request goes nowhere and the
    /// person waits for the whole answer time before being told the server is unreachable,
    /// while the server is in fact there.
    #[tokio::test]
    async fn a_connection_that_died_unseen_was_used_again_with_the_old_idle_time() {
        let s = setup(KEEP_ALIVE, timing(OLD_POOL_IDLE)).await;
        let (status, _, _) = sign_in(&s).await;
        assert_eq!(status, StatusCode::OK);
        s.wire.go_dark();
        tokio::time::sleep(Duration::from_millis(700)).await;

        let (status, body, took) = sign_in(&s).await;
        assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
        assert!(body.contains("server_unreachable"), "{body}");
        assert!(body.contains("stopped answering"), "{body}");
        assert!(
            took >= Duration::from_millis(1900),
            "gave up after {took:?}"
        );
        // It never tried a new connection, and the server was never asked a second time.
        assert_eq!(s.wire.connections(), 1);
        assert_eq!(s.answered.load(Ordering::SeqCst), 1);
        // Not sent again either: a request that may have reached the server is not repeated.
    }

    /// The fix: a connection unused for longer than the idle time is not used again. The
    /// same dead connection, the same wait, and the request goes out on a new one at once.
    #[tokio::test]
    async fn a_connection_that_died_unseen_is_not_used_again_after_the_idle_time() {
        let s = setup(KEEP_ALIVE, timing(Duration::from_millis(300))).await;
        let (status, _, _) = sign_in(&s).await;
        assert_eq!(status, StatusCode::OK);
        s.wire.go_dark();
        tokio::time::sleep(Duration::from_millis(700)).await;

        let (status, body, took) = sign_in(&s).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(took < Duration::from_millis(1800), "took {took:?}");
        assert_eq!(s.wire.connections(), 2, "a new connection was made");
        assert_eq!(s.answered.load(Ordering::SeqCst), 2);
    }

    /// The school server now closes a connection nobody has used for its keep-alive time
    /// (it never did before), and a client that still held it notices and connects again:
    /// nobody sees an error.
    #[tokio::test]
    async fn the_server_closes_an_idle_connection_and_the_client_connects_again() {
        // A second and a half stands in for the two minutes of the real keep-alive.
        let s = setup(Duration::from_millis(1500), timing(OLD_POOL_IDLE)).await;
        let (status, _, _) = sign_in(&s).await;
        assert_eq!(status, StatusCode::OK);
        // Used again within the keep-alive: the same connection.
        tokio::time::sleep(Duration::from_millis(100)).await;
        let (status, _, _) = sign_in(&s).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(s.wire.connections(), 1, "one connection for both");

        tokio::time::sleep(Duration::from_millis(3000)).await;
        let (status, body, _) = sign_in(&s).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(s.wire.connections(), 2, "the server had closed the first");
        assert_eq!(s.answered.load(Ordering::SeqCst), 3);
    }

    /// A request that fails before it is sent (here: the connection is cut the moment it is
    /// made, before anything could go over it) is sent once more, and only once.
    #[tokio::test]
    async fn a_request_that_failed_before_it_was_sent_is_sent_once_more() {
        let s = setup(KEEP_ALIVE, timing(POOL_IDLE)).await;
        s.wire.drop_next.store(1, Ordering::SeqCst);
        let (status, body, _) = sign_in(&s).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(
            s.wire.connections(),
            2,
            "the first was cut, the second carried it"
        );
        assert_eq!(
            s.answered.load(Ordering::SeqCst),
            1,
            "the server saw it once"
        );
    }

    /// Cut twice in a row: the person is told, after two attempts and no more, and it is
    /// said as what it was (never sent), so a change would be queued as not yet applied.
    #[tokio::test]
    async fn a_request_is_not_sent_a_third_time() {
        let s = setup(KEEP_ALIVE, timing(POOL_IDLE)).await;
        s.wire.drop_next.store(2, Ordering::SeqCst);
        let (status, body, _) = sign_in(&s).await;
        assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
        assert!(body.contains("could not be reached"), "{body}");
        assert_eq!(s.wire.connections(), 2);
        assert_eq!(s.answered.load(Ordering::SeqCst), 0);
        // The wire is whole again: the next request goes through.
        let (status, _, _) = sign_in(&s).await;
        assert_eq!(status, StatusCode::OK);
    }

    /// A server that is too busy to take a connection for a moment: the attempt runs out
    /// of time, nothing was sent, and the second attempt finds the server there. (The most
    /// likely story behind the 16 refused sign-ins of the 24-hour run: measured on a busy
    /// test server, one new connection in a hundred took over a second.)
    #[tokio::test]
    async fn a_connection_that_took_too_long_to_make_is_tried_once_more() {
        let s = setup(KEEP_ALIVE, timing(POOL_IDLE)).await;
        s.wire.stall_next.store(1, Ordering::SeqCst);
        let (status, body, took) = sign_in(&s).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(
            took >= Duration::from_millis(450),
            "the first attempt waited: {took:?}"
        );
        assert_eq!(s.wire.connections(), 2);
        assert_eq!(
            s.answered.load(Ordering::SeqCst),
            1,
            "the server saw it once"
        );

        // Twice in a row the server is taken to be away: said after two waits, not three.
        let fresh = setup(KEEP_ALIVE, timing(POOL_IDLE)).await;
        fresh.wire.stall_next.store(5, Ordering::SeqCst);
        let (status, body, _) = sign_in(&fresh).await;
        assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
        assert!(body.contains("could not be reached"), "{body}");
        assert_eq!(fresh.wire.connections(), 2, "two attempts, not three");
    }

    #[test]
    fn the_client_lets_go_of_a_connection_long_before_the_server_does() {
        assert_eq!(ClientTiming::default().pool_idle, POOL_IDLE);
        assert!(POOL_IDLE * 2 <= KEEP_ALIVE);
        // Clients up to v0.6.1 kept a connection for 90 s: still below the keep-alive, so a
        // school that upgrades its server first gets no new failures from its old clients.
        assert!(OLD_POOL_IDLE < KEEP_ALIVE);
    }
}
