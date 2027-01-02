//! Real-socket provider over `std::net::TcpStream`.
//!
//! This provider opens real TCP sockets on the host and optionally wraps
//! either side in explicit Rustls client/server policy. Nothing in the
//! compiler constructs it implicitly: a host that wants a program to reach the
//! network must build one and pass it to
//! `hosted_interpreter::execute_network_command` itself.
//!
//! Every provider operation runs under one aggregate monotonic deadline drawn
//! from the caller-selected [`DeadlinePolicy`]. Name resolution, each
//! candidate address, the TLS handshake, each partial write, each retried
//! read, and each readiness wait draw down that single budget; nothing
//! restarts it. Between `start_invocation` and `settle` all operations share
//! one deadline instead of starting their own. [`super::deadline`] states the difference between a
//! per-syscall timeout, an operation deadline, and the evaluator's invocation
//! budget.

use std::collections::BTreeMap;
use std::io::{ErrorKind, Read as _, Write as _};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use super::deadline::{deadline_expired, Deadline, DeadlinePolicy, DeadlineSocket};
use super::resolver::{NameResolver, ResolveFailure, SystemResolver};
use super::{
    HttpFailure, NetworkFailure, NetworkProvider, ProviderConnection, ProviderListener, WaitState,
};
use crate::network_io_ops;

#[cfg(feature = "unstable-native-host-internal")]
mod pending;
#[cfg(feature = "unstable-native-host-internal")]
pub use pending::{PeerInterrupt, PendingPeer};

/// Largest host-supplied HTTPS POST origin allowlist.
pub const MAX_HTTPS_POST_ORIGINS: usize = 8;

/// A [`NetworkProvider`] over blocking `std::net` sockets.
///
/// **This opens real network connections.** Plain operations send cleartext;
/// TLS operations use only explicitly installed Rustls policy. There is no
/// proxying. The compiler, reference interpreter's effect-free paths, and
/// fixture-driven test seams never construct this provider implicitly.
#[derive(Debug)]
pub struct TcpNetworkProvider {
    streams: BTreeMap<u64, TransportStream>,
    listeners: BTreeMap<u64, TcpListener>,
    /// The peer a listener wait found, at most one per listener, until
    /// `accept` takes it.
    waiting: BTreeMap<u64, TcpStream>,
    next_token: u64,
    next_listener_token: u64,
    tls_config: Arc<rustls::ClientConfig>,
    server_tls_config: Option<Arc<rustls::ServerConfig>>,
    policy: DeadlinePolicy,
    /// The running invocation's deadline, from `start_invocation` to `settle`.
    invocation: Option<Deadline>,
    resolver: Arc<dyn NameResolver>,
    #[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
    https_client: Option<crate::https_client::HttpsClient>,
    #[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
    https_post_origins: Vec<reqwest::Url>,
    #[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
    https_redirect: Option<super::redirect::RedirectAuthority>,
}

/// One established transport. The TLS variants keep the connection and the
/// socket separate so every syscall a rustls call performs can be routed
/// through a [`DeadlineSocket`] and charged to the operation deadline.
#[derive(Debug)]
enum TransportStream {
    Tcp(TcpStream),
    TlsClient(Box<rustls::ClientConnection>, TcpStream),
    TlsServer(Box<rustls::ServerConnection>, TcpStream),
}

/// Socket readiness alone misses decrypted bytes and includes partial records.
/// Feed Rustls without consuming application data. A later recv drains it.
fn wait_tls<T: rustls::SideData>(
    tls: &mut rustls::ConnectionCommon<T>,
    socket: &mut TcpStream,
    deadline: &Deadline,
    timeout_ms: u32,
) -> Result<WaitState, NetworkFailure> {
    let failed = NetworkFailure::TransferFailed;
    let cap = Duration::from_millis(u64::from(timeout_ms));
    let start = std::time::Instant::now();
    let mut polls = 0;
    loop {
        if deadline.expired() {
            return Ok(WaitState::Timeout);
        }
        match tls.reader().into_first_chunk() {
            Ok([]) => return Ok(WaitState::Closed),
            Ok(_) => return Ok(WaitState::Readable),
            Err(error) if error.kind() == ErrorKind::WouldBlock => {}
            Err(_) => return Err(failed),
        }
        let read = if timeout_ms == 0 {
            // Bound control-only traffic even when new records keep arriving.
            if polls == 16 {
                return Ok(WaitState::Timeout);
            }
            polls += 1;
            socket.set_nonblocking(true).map_err(|_| failed)?;
            let read = tls.read_tls(socket);
            socket.set_nonblocking(false).map_err(|_| failed)?;
            read
        } else {
            let left = cap.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Ok(WaitState::Timeout);
            }
            let Some(slice) = deadline.slice_capped(left) else {
                return Ok(WaitState::Timeout);
            };
            let original = socket.read_timeout().map_err(|_| failed)?;
            socket.set_read_timeout(Some(slice)).map_err(|_| failed)?;
            let read = tls.read_tls(socket);
            socket.set_read_timeout(original).map_err(|_| failed)?;
            read
        };
        match read {
            Ok(_) => {
                tls.process_new_packets().map_err(|_| failed)?;
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => return classify_wait_error(&error),
        }
    }
}

impl TransportStream {
    fn socket(&self) -> &TcpStream {
        match self {
            Self::Tcp(socket) | Self::TlsClient(_, socket) | Self::TlsServer(_, socket) => socket,
        }
    }

    fn socket_mut(&mut self) -> &mut TcpStream {
        match self {
            Self::Tcp(socket) | Self::TlsClient(_, socket) | Self::TlsServer(_, socket) => socket,
        }
    }

    /// Read once, with every underlying syscall bounded by `deadline`.
    fn read_bounded(&mut self, deadline: &Deadline, buffer: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Tcp(socket) => DeadlineSocket::new(socket, deadline).read(buffer),
            Self::TlsClient(connection, socket) => {
                let mut bounded = DeadlineSocket::new(socket, deadline);
                rustls::Stream::new(connection.as_mut(), &mut bounded).read(buffer)
            }
            Self::TlsServer(connection, socket) => {
                let mut bounded = DeadlineSocket::new(socket, deadline);
                rustls::Stream::new(connection.as_mut(), &mut bounded).read(buffer)
            }
        }
    }

    /// Write once, with every underlying syscall bounded by `deadline`.
    fn write_bounded(&mut self, deadline: &Deadline, bytes: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Tcp(socket) => DeadlineSocket::new(socket, deadline).write(bytes),
            Self::TlsClient(connection, socket) => {
                let mut bounded = DeadlineSocket::new(socket, deadline);
                rustls::Stream::new(connection.as_mut(), &mut bounded).write(bytes)
            }
            Self::TlsServer(connection, socket) => {
                let mut bounded = DeadlineSocket::new(socket, deadline);
                rustls::Stream::new(connection.as_mut(), &mut bounded).write(bytes)
            }
        }
    }

    /// Flush, with every underlying syscall bounded by `deadline`.
    fn flush_bounded(&mut self, deadline: &Deadline) -> std::io::Result<()> {
        match self {
            Self::Tcp(socket) => DeadlineSocket::new(socket, deadline).flush(),
            Self::TlsClient(connection, socket) => {
                let mut bounded = DeadlineSocket::new(socket, deadline);
                rustls::Stream::new(connection.as_mut(), &mut bounded).flush()
            }
            Self::TlsServer(connection, socket) => {
                let mut bounded = DeadlineSocket::new(socket, deadline);
                rustls::Stream::new(connection.as_mut(), &mut bounded).flush()
            }
        }
    }
}

impl Default for TcpNetworkProvider {
    fn default() -> Self {
        let roots =
            rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let tls_config = rustls::ClientConfig::builder_with_provider(Arc::new(
            crate::https_client::ring_provider(),
        ))
        .with_safe_default_protocol_versions()
        .expect("rustls ring provider has safe protocol versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
        #[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
        let https_client = crate::https_client::HttpsClient::with_tls_config(
            crate::https_client::HttpsClientConfig::default(),
            tls_config.clone(),
        )
        .ok();
        Self {
            streams: BTreeMap::new(),
            listeners: BTreeMap::new(),
            waiting: BTreeMap::new(),
            next_token: 0,
            next_listener_token: 0,
            tls_config: Arc::new(tls_config),
            server_tls_config: None,
            policy: DeadlinePolicy::default(),
            invocation: None,
            resolver: Arc::new(SystemResolver::new()),
            #[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
            https_client,
            #[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
            https_post_origins: Vec::new(),
            #[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
            https_redirect: None,
        }
    }
}

impl TcpNetworkProvider {
    /// Create a provider holding no connections.
    pub fn new() -> Self {
        Self::default()
    }

    /// Create a provider whose side-effecting HTTPS POST operation is
    /// restricted to these host-selected origins. An empty list is valid and
    /// denies every POST request.
    #[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
    pub fn with_https_post_origins(origins: &[&str]) -> Result<Self, HttpFailure> {
        let mut provider = Self::new();
        provider.set_https_post_origins(origins)?;
        Ok(provider)
    }

    /// Replace the host-selected HTTPS POST origin allowlist. Every entry is
    /// a canonical HTTPS origin without credentials, path, query, or fragment.
    /// A failed update preserves the previous allowlist.
    #[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
    pub fn set_https_post_origins(&mut self, origins: &[&str]) -> Result<(), HttpFailure> {
        self.https_post_origins = parse_https_post_origins(origins)?;
        Ok(())
    }

    /// Authorize the origins and redirect ceiling of `https_get_redirect`.
    /// Without this every such request is denied. `https_get` is unaffected.
    #[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
    pub fn set_https_redirect_authority(&mut self, authority: super::redirect::RedirectAuthority) {
        self.https_redirect = Some(authority);
    }

    /// GET under an explicit redirect policy and one aggregate deadline that
    /// covers every hop.
    #[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
    pub fn https_get_with_redirect_policy(
        &self,
        url: &str,
        policy: super::redirect::RedirectPolicy,
        max: usize,
    ) -> Result<super::redirect::RedirectResponse, HttpFailure> {
        let authority = self
            .https_redirect
            .as_ref()
            .ok_or(HttpFailure::AuthorityDenied)?;
        let client = self
            .https_client
            .as_ref()
            .ok_or(HttpFailure::TransportFailed)?;
        let deadline = self.policy.start();
        super::redirect::fetch(
            url,
            policy,
            max,
            authority,
            &deadline,
            |url, max, remaining| {
                client
                    .get_hop(url.clone(), max, remaining)
                    .map_err(map_https_error)
            },
        )
    }

    /// Create a provider with an explicitly constructed Rustls client policy.
    /// This is useful for private roots and deterministic local conformance;
    /// callers remain responsible for choosing an appropriate trust store.
    pub fn with_tls_config(config: Arc<rustls::ClientConfig>) -> Self {
        let mut provider = Self::default();
        #[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
        {
            provider.https_client = crate::https_client::HttpsClient::with_tls_config(
                crate::https_client::HttpsClientConfig::default(),
                config.as_ref().clone(),
            )
            .ok();
        }
        provider.tls_config = config;
        provider
    }

    /// Create a provider with explicit client and server TLS policies.
    /// Server-side TLS remains unavailable unless the host supplies the
    /// certificate chain and private key through this constructor.
    pub fn with_tls_configs(
        client: Arc<rustls::ClientConfig>,
        server: Arc<rustls::ServerConfig>,
    ) -> Self {
        let mut provider = Self::with_tls_config(client);
        provider.server_tls_config = Some(server);
        provider
    }

    /// Create a provider that serves inbound TLS under `server` and keeps
    /// the default public-root client policy. Useful for a caller that only
    /// ever accepts under this exact provider and never dials out through
    /// it, so it never needs to construct a client policy of its own.
    pub fn with_server_tls_config(server: Arc<rustls::ServerConfig>) -> Self {
        let mut provider = Self::default();
        provider.server_tls_config = Some(server);
        provider
    }

    /// Select the budget of one invocation, and of one operation when a host
    /// calls this provider directly. The budget is clamped to [`super::deadline::MAX_OPERATION_DEADLINE`], so no host
    /// configuration produces an unbounded operation.
    #[must_use]
    pub fn with_deadline_policy(mut self, policy: DeadlinePolicy) -> Self {
        self.policy = policy;
        self
    }

    /// Install an explicitly injected bounded name resolver in place of the
    /// shipped [`SystemResolver`].
    #[must_use]
    pub fn with_resolver(mut self, resolver: Arc<dyn NameResolver>) -> Self {
        self.resolver = resolver;
        self
    }

    /// The aggregate deadline policy in force.
    #[must_use]
    pub fn deadline_policy(&self) -> &DeadlinePolicy {
        &self.policy
    }

    /// The invocation's deadline, or a fresh one for a direct host call.
    fn deadline(&self) -> Deadline {
        self.invocation
            .clone()
            .unwrap_or_else(|| self.policy.start())
    }

    fn stream_mut(
        &mut self,
        connection: ProviderConnection,
    ) -> Result<&mut TransportStream, NetworkFailure> {
        self.streams
            .get_mut(&connection.token())
            .ok_or(NetworkFailure::UnknownHandle)
    }

    /// Resolve and connect within one aggregate deadline.
    ///
    /// Resolution is charged to the same budget as the connection attempts,
    /// and each candidate address receives only what is *left*, so several
    /// failing addresses cannot multiply the budget.
    fn connect_socket(
        &self,
        host: &str,
        port: u16,
        deadline: &Deadline,
    ) -> Result<TcpStream, NetworkFailure> {
        validate_endpoint(host, port)?;
        let budget = deadline.remaining().ok_or(NetworkFailure::ConnectFailed)?;
        let addresses =
            self.resolver
                .resolve(host, port, budget)
                .map_err(|failure| match failure {
                    ResolveFailure::InvalidEndpoint => NetworkFailure::InvalidEndpoint,
                    ResolveFailure::NotFound | ResolveFailure::DeadlineExceeded => {
                        NetworkFailure::ConnectFailed
                    }
                })?;
        for address in addresses {
            let Some(slice) = deadline.slice() else {
                break;
            };
            if let Ok(connected) = TcpStream::connect_timeout(&address, slice) {
                apply_remaining(&connected, deadline).map_err(|_| NetworkFailure::ConnectFailed)?;
                return Ok(connected);
            }
        }
        Err(NetworkFailure::ConnectFailed)
    }

    fn insert_stream(
        &mut self,
        stream: TransportStream,
    ) -> Result<ProviderConnection, NetworkFailure> {
        let token = self.next_token;
        self.next_token = token
            .checked_add(1)
            .ok_or(NetworkFailure::CapacityExceeded)?;
        self.streams.insert(token, stream);
        Ok(ProviderConnection::new(token))
    }

    fn accept_socket(
        &mut self,
        listener: ProviderListener,
        deadline: &Deadline,
    ) -> Result<TcpStream, NetworkFailure> {
        let mut found = self.waiting.remove(&listener.token());
        let listener = self
            .listeners
            .get(&listener.token())
            .ok_or(NetworkFailure::UnknownHandle)?;
        let stream = loop {
            if let Some(stream) = found.take() {
                break stream;
            }
            match listener.accept() {
                Ok((stream, _)) => break stream,
                // An interrupted call keeps the same deadline; it never
                // restarts one.
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    if deadline.expired() {
                        return Err(NetworkFailure::AcceptFailed);
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(_) => return Err(NetworkFailure::AcceptFailed),
            }
        };
        stream
            .set_nonblocking(false)
            .map_err(|_| NetworkFailure::AcceptFailed)?;
        apply_remaining(&stream, deadline).map_err(|_| NetworkFailure::AcceptFailed)?;
        Ok(stream)
    }
}

/// Apply what is left of the aggregate deadline as this socket's per-syscall
/// timeout. It is refreshed before every blocking call, so a later call can
/// only ever get a shorter slice.
fn apply_remaining(socket: &TcpStream, deadline: &Deadline) -> std::io::Result<()> {
    let slice = deadline.slice().ok_or_else(deadline_expired)?;
    socket.set_read_timeout(Some(slice))?;
    socket.set_write_timeout(Some(slice))
}

/// Reject endpoints the evaluator already excludes, so a direct library caller
/// gets the same closed shape.
fn validate_endpoint(host: &str, port: u16) -> Result<(), NetworkFailure> {
    let host_bytes = host.len() as u64;
    if host.is_empty()
        || host_bytes > network_io_ops::MAX_HOST_BYTES
        || host.as_bytes().contains(&0)
        || port == 0
    {
        return Err(NetworkFailure::InvalidEndpoint);
    }
    Ok(())
}

fn classify_wait_error(error: &std::io::Error) -> Result<WaitState, NetworkFailure> {
    match error.kind() {
        ErrorKind::WouldBlock | ErrorKind::TimedOut => Ok(WaitState::Timeout),
        _ => Err(NetworkFailure::TransferFailed),
    }
}

/// Stable refusal for building a server TLS policy from raw certificate and
/// private-key bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServerTlsConfigFailure {
    /// The certificate is not valid DER, the key is not a valid PKCS#8 DER
    /// private key, or the key does not match the certificate.
    InvalidCertificateOrKey,
}

/// Build a TLS 1.2/1.3 server policy presenting exactly one leaf certificate
/// (DER) and its PKCS#8 private key (DER). This is the only way a
/// [`TcpNetworkProvider`] gains server-side TLS
/// ([`TcpNetworkProvider::with_tls_configs`],
/// [`TcpNetworkProvider::with_server_tls_config`]); nothing here reads a
/// filesystem path, names a secret reference, or mints authority of its own
/// -- the caller must already hold these exact bytes from operator-granted
/// material.
pub fn server_tls_config_from_der(
    certificate_der: Vec<u8>,
    private_key_der: Vec<u8>,
) -> Result<Arc<rustls::ServerConfig>, ServerTlsConfigFailure> {
    let certificate = rustls::pki_types::CertificateDer::from(certificate_der);
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(private_key_der);
    let config =
        rustls::ServerConfig::builder_with_provider(Arc::new(crate::https_client::ring_provider()))
            .with_safe_default_protocol_versions()
            .expect("rustls ring provider has safe protocol versions")
            .with_no_client_auth()
            .with_single_cert(vec![certificate], key.into())
            .map_err(|_| ServerTlsConfigFailure::InvalidCertificateOrKey)?;
    Ok(Arc::new(config))
}

/// Stable refusal for building a client TLS policy trusting one additional
/// root certificate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClientTlsConfigFailure {
    /// The supplied bytes are not a valid DER certificate.
    InvalidCertificate,
}

/// Build a client TLS policy that trusts exactly `root_certificate_der`
/// (DER) and nothing else -- no public root is installed. Hosts and tests
/// that must validate a private or test certificate authority use this
/// instead of depending on `rustls` directly.
pub fn client_tls_config_trusting(
    root_certificate_der: Vec<u8>,
) -> Result<Arc<rustls::ClientConfig>, ClientTlsConfigFailure> {
    let mut roots = rustls::RootCertStore::empty();
    roots
        .add(rustls::pki_types::CertificateDer::from(
            root_certificate_der,
        ))
        .map_err(|_| ClientTlsConfigFailure::InvalidCertificate)?;
    let config =
        rustls::ClientConfig::builder_with_provider(Arc::new(crate::https_client::ring_provider()))
            .with_safe_default_protocol_versions()
            .expect("rustls ring provider has safe protocol versions")
            .with_root_certificates(roots)
            .with_no_client_auth();
    Ok(Arc::new(config))
}

#[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
pub(super) fn parse_https_post_origins(origins: &[&str]) -> Result<Vec<reqwest::Url>, HttpFailure> {
    if origins.len() > MAX_HTTPS_POST_ORIGINS {
        return Err(HttpFailure::AuthorityDenied);
    }
    origins
        .iter()
        .map(|origin| {
            let parsed = reqwest::Url::parse(origin).map_err(|_| HttpFailure::AuthorityDenied)?;
            if origin.is_empty()
                || origin.len() > crate::https_client::MAX_HTTPS_POST_URL_BYTES
                || parsed.scheme() != "https"
                || parsed.host_str().is_none()
                || has_https_userinfo(origin)
                || parsed.password().is_some()
                || parsed.path() != "/"
                || parsed.query().is_some()
                || parsed.fragment().is_some()
            {
                return Err(HttpFailure::AuthorityDenied);
            }
            Ok(parsed)
        })
        .collect()
}

#[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
fn parse_https_post_url(url: &str) -> Result<reqwest::Url, HttpFailure> {
    if url.is_empty()
        || url.len() > crate::https_client::MAX_HTTPS_POST_URL_BYTES
        || url.as_bytes().contains(&0)
    {
        return Err(HttpFailure::InvalidUrl);
    }
    let parsed = reqwest::Url::parse(url).map_err(|_| HttpFailure::InvalidUrl)?;
    if parsed.scheme() != "https" {
        return Err(HttpFailure::InsecureScheme);
    }
    if parsed.host_str().is_none()
        || has_https_userinfo(url)
        || parsed.password().is_some()
        || parsed.fragment().is_some()
    {
        return Err(HttpFailure::InvalidUrl);
    }
    Ok(parsed)
}

#[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
fn has_https_userinfo(url: &str) -> bool {
    let Some((_, authority_and_rest)) = url.split_once("://") else {
        return false;
    };
    let authority_end = authority_and_rest
        .bytes()
        .position(|byte| matches!(byte, b'/' | b'?' | b'#'))
        .unwrap_or(authority_and_rest.len());
    authority_and_rest[..authority_end].contains('@')
}

#[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
fn same_https_origin(left: &reqwest::Url, right: &reqwest::Url) -> bool {
    left.scheme() == right.scheme()
        && left.host_str() == right.host_str()
        && left.port_or_known_default() == right.port_or_known_default()
}

#[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
pub(super) fn map_https_error(error: crate::https_client::HttpsError) -> HttpFailure {
    match error {
        crate::https_client::HttpsError::InvalidConfiguration => HttpFailure::ResponseTooLarge,
        crate::https_client::HttpsError::InvalidUrl => HttpFailure::InvalidUrl,
        crate::https_client::HttpsError::InsecureScheme => HttpFailure::InsecureScheme,
        // Once Reqwest starts a POST, it cannot prove whether the peer
        // observed the request. The closed provider surface deliberately
        // keeps every such failure as conservative transport uncertainty.
        crate::https_client::HttpsError::TransportFailed => HttpFailure::TransportFailed,
        crate::https_client::HttpsError::ResponseTooLarge => HttpFailure::ResponseTooLarge,
        crate::https_client::HttpsError::UnsupportedVersion => HttpFailure::UnsupportedVersion,
    }
}

impl NetworkProvider for TcpNetworkProvider {
    fn start_invocation(&mut self) -> Option<Deadline> {
        self.invocation = Some(self.policy.start());
        self.invocation.clone()
    }

    #[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
    fn https_get(&mut self, url: &str, max: usize) -> Result<Vec<u8>, HttpFailure> {
        let client = self
            .https_client
            .as_ref()
            .ok_or(HttpFailure::TransportFailed)?;
        client.get_canonical(url, max).map_err(map_https_error)
    }

    #[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
    fn https_get_public(
        &mut self,
        url: &str,
        follow: usize,
        observe: bool,
        max: usize,
    ) -> Result<Vec<u8>, HttpFailure> {
        let authority = self
            .https_redirect
            .as_ref()
            .ok_or(HttpFailure::AuthorityDenied)?;
        let policy = super::redirect::RedirectPolicy { follow, observe };
        let deadline = self
            .invocation
            .clone()
            .unwrap_or_else(|| self.policy.start());
        super::public::fetch(
            url,
            policy,
            max,
            authority,
            &deadline,
            self.resolver.as_ref(),
        )?
        .canonical_http1_bytes(max)
    }

    #[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
    fn https_get_redirect(
        &mut self,
        url: &str,
        follow: usize,
        observe: bool,
        max: usize,
    ) -> Result<Vec<u8>, HttpFailure> {
        let policy = super::redirect::RedirectPolicy { follow, observe };
        self.https_get_with_redirect_policy(url, policy, max)?
            .canonical_http1_bytes(max)
    }

    #[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
    fn https_post(&mut self, url: &str, body: &[u8], max: usize) -> Result<Vec<u8>, HttpFailure> {
        let parsed = parse_https_post_url(url)?;
        if !self
            .https_post_origins
            .iter()
            .any(|origin| same_https_origin(origin, &parsed))
        {
            return Err(HttpFailure::AuthorityDenied);
        }
        let client = self
            .https_client
            .as_ref()
            .ok_or(HttpFailure::TransportFailed)?;
        client
            .post_canonical(url, body, max)
            .map_err(map_https_error)
    }

    fn connect(&mut self, host: &str, port: u16) -> Result<ProviderConnection, NetworkFailure> {
        let deadline = self.deadline();
        let stream = self.connect_socket(host, port, &deadline)?;
        self.insert_stream(TransportStream::Tcp(stream))
    }

    fn connect_tls(&mut self, host: &str, port: u16) -> Result<ProviderConnection, NetworkFailure> {
        // Resolution, every candidate address, and the whole handshake share
        // one budget.
        let deadline = self.deadline();
        let mut socket = self.connect_socket(host, port, &deadline)?;
        let server_name = rustls::pki_types::ServerName::try_from(host.to_owned())
            .map_err(|_| NetworkFailure::InvalidEndpoint)?;
        let mut connection = rustls::ClientConnection::new(self.tls_config.clone(), server_name)
            .map_err(|_| NetworkFailure::TlsFailed)?;
        {
            let mut bounded = DeadlineSocket::new(&mut socket, &deadline);
            connection
                .complete_io(&mut bounded)
                .map_err(|_| NetworkFailure::TlsFailed)?;
        }
        self.insert_stream(TransportStream::TlsClient(Box::new(connection), socket))
    }

    fn listen(&mut self, host: &str, port: u16) -> Result<ProviderListener, NetworkFailure> {
        validate_endpoint(host, port)?;
        let deadline = self.deadline();
        let budget = deadline.remaining().ok_or(NetworkFailure::ListenFailed)?;
        let addresses =
            self.resolver
                .resolve(host, port, budget)
                .map_err(|failure| match failure {
                    ResolveFailure::InvalidEndpoint => NetworkFailure::InvalidEndpoint,
                    ResolveFailure::NotFound | ResolveFailure::DeadlineExceeded => {
                        NetworkFailure::ListenFailed
                    }
                })?;
        let mut listener = None;
        for address in addresses {
            if deadline.expired() {
                break;
            }
            if let Ok(bound) = TcpListener::bind(address) {
                listener = Some(bound);
                break;
            }
        }
        let listener = listener.ok_or(NetworkFailure::ListenFailed)?;
        if deadline.expired() {
            return Err(NetworkFailure::ListenFailed);
        }
        listener
            .set_nonblocking(true)
            .map_err(|_| NetworkFailure::ListenFailed)?;
        let token = self.next_listener_token;
        self.next_listener_token = token
            .checked_add(1)
            .ok_or(NetworkFailure::CapacityExceeded)?;
        self.listeners.insert(token, listener);
        Ok(ProviderListener::new(token))
    }

    fn wait_listener(
        &mut self,
        listener: ProviderListener,
        timeout_ms: u32,
    ) -> Result<WaitState, NetworkFailure> {
        let deadline = self.deadline();
        let token = listener.token();
        let socket = self
            .listeners
            .get(&token)
            .ok_or(NetworkFailure::UnknownHandle)?;
        if deadline.expired() {
            return Ok(WaitState::Timeout);
        }
        if self.waiting.contains_key(&token) {
            return Ok(WaitState::Readable);
        }
        let started = std::time::Instant::now();
        let timeout = Duration::from_millis(u64::from(timeout_ms));
        loop {
            match socket.accept() {
                Ok((stream, _)) => {
                    if deadline.expired() {
                        return Ok(WaitState::Timeout);
                    }
                    self.waiting.insert(token, stream);
                    return Ok(WaitState::Readable);
                }
                // An interrupted call, or a peer that left the queue before it
                // was taken, never restarts the wait.
                Err(error)
                    if matches!(
                        error.kind(),
                        ErrorKind::WouldBlock
                            | ErrorKind::Interrupted
                            | ErrorKind::ConnectionAborted
                    ) =>
                {
                    if deadline.expired() || started.elapsed() >= timeout {
                        return Ok(WaitState::Timeout);
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(_) => return Err(NetworkFailure::TransferFailed),
            }
        }
    }

    fn accept(&mut self, listener: ProviderListener) -> Result<ProviderConnection, NetworkFailure> {
        let deadline = self.deadline();
        let stream = self.accept_socket(listener, &deadline)?;
        self.insert_stream(TransportStream::Tcp(stream))
    }

    fn accept_tls(
        &mut self,
        listener: ProviderListener,
    ) -> Result<ProviderConnection, NetworkFailure> {
        let deadline = self.deadline();
        let mut socket = self.accept_socket(listener, &deadline)?;
        let config = self
            .server_tls_config
            .clone()
            .ok_or(NetworkFailure::AuthorityDenied)?;
        let mut connection =
            rustls::ServerConnection::new(config).map_err(|_| NetworkFailure::TlsFailed)?;
        {
            let mut bounded = DeadlineSocket::new(&mut socket, &deadline);
            connection
                .complete_io(&mut bounded)
                .map_err(|_| NetworkFailure::TlsFailed)?;
        }
        self.insert_stream(TransportStream::TlsServer(Box::new(connection), socket))
    }

    fn close_listener(&mut self, listener: ProviderListener) -> Result<(), NetworkFailure> {
        self.waiting.remove(&listener.token());
        self.listeners
            .remove(&listener.token())
            .map(|_| ())
            .ok_or(NetworkFailure::UnknownHandle)
    }

    fn send(
        &mut self,
        connection: ProviderConnection,
        bytes: &[u8],
    ) -> Result<usize, NetworkFailure> {
        // One deadline covers every partial write and the flush, so a peer
        // that accepts one byte at a time cannot extend the operation.
        let deadline = self.deadline();
        let stream = self.stream_mut(connection)?;
        let mut written = 0usize;
        while written < bytes.len() {
            match stream.write_bounded(&deadline, &bytes[written..]) {
                Ok(0) => return Err(NetworkFailure::TransferFailed),
                Ok(count) => written += count,
                // An interrupted call resumes against the same deadline.
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return Err(NetworkFailure::TransferFailed),
            }
        }
        loop {
            match stream.flush_bounded(&deadline) {
                Ok(()) => break,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return Err(NetworkFailure::TransferFailed),
            }
        }
        Ok(bytes.len())
    }

    fn recv(
        &mut self,
        connection: ProviderConnection,
        max: usize,
    ) -> Result<Vec<u8>, NetworkFailure> {
        let deadline = self.deadline();
        let stream = self.stream_mut(connection)?;
        let mut buffer = vec![0u8; max];
        loop {
            match stream.read_bounded(&deadline, &mut buffer) {
                Ok(count) => {
                    buffer.truncate(count);
                    return Ok(buffer);
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return Err(NetworkFailure::TransferFailed),
            }
        }
    }

    fn wait(
        &mut self,
        connection: ProviderConnection,
        timeout_ms: u32,
    ) -> Result<WaitState, NetworkFailure> {
        let deadline = self.deadline();
        let stream = self.stream_mut(connection)?;
        match stream {
            TransportStream::TlsClient(client, socket) => {
                return wait_tls(client, socket, &deadline, timeout_ms)
            }
            TransportStream::TlsServer(server, socket) => {
                return wait_tls(server, socket, &deadline, timeout_ms)
            }
            TransportStream::Tcp(_) => {}
        }
        let mut probe = [0u8; 1];
        let observed = if timeout_ms == 0 {
            stream
                .socket_mut()
                .set_nonblocking(true)
                .map_err(|_| NetworkFailure::TransferFailed)?;
            let peeked = stream.socket().peek(&mut probe);
            stream
                .socket_mut()
                .set_nonblocking(false)
                .map_err(|_| NetworkFailure::TransferFailed)?;
            peeked
        } else {
            // The program's own timeout is a cap, never a licence to wait past
            // the operation deadline.
            let Some(slice) = deadline.slice_capped(Duration::from_millis(u64::from(timeout_ms)))
            else {
                return Ok(WaitState::Timeout);
            };
            stream
                .socket_mut()
                .set_read_timeout(Some(slice))
                .map_err(|_| NetworkFailure::TransferFailed)?;
            let peeked = stream.socket().peek(&mut probe);
            let restored = deadline
                .slice()
                .unwrap_or(super::deadline::MIN_SYSCALL_SLICE);
            stream
                .socket_mut()
                .set_read_timeout(Some(restored))
                .map_err(|_| NetworkFailure::TransferFailed)?;
            peeked
        };
        match observed {
            Ok(0) => Ok(WaitState::Closed),
            Ok(_) => Ok(WaitState::Readable),
            Err(error) => classify_wait_error(&error),
        }
    }

    fn close(&mut self, connection: ProviderConnection) -> Result<(), NetworkFailure> {
        let stream = self
            .streams
            .remove(&connection.token())
            .ok_or(NetworkFailure::UnknownHandle)?;
        // A peer that already reset the connection makes shutdown fail; the
        // program observes success because the handle is released either way.
        let _ = stream.socket().shutdown(Shutdown::Both);
        Ok(())
    }

    fn settle(&mut self) {
        self.invocation = None;
        for (_, stream) in std::mem::take(&mut self.streams) {
            let _ = stream.socket().shutdown(Shutdown::Both);
        }
        self.waiting.clear();
        self.listeners.clear();
        // A timed-out connect leaves no retained connection, and the resolver
        // reaps whatever worker its caller stopped waiting on.
        self.resolver.settle();
    }
}

#[cfg(test)]
#[path = "tcp/deadline_tests.rs"]
mod deadline_tests;

#[cfg(test)]
#[path = "tcp/tls_rejection_tests.rs"]
mod tls_rejection_tests;

#[cfg(test)]
#[path = "tcp/https_post_tests.rs"]
mod https_post_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn decode64(input: &str) -> Vec<u8> {
        fn digit(byte: u8) -> Option<u8> {
            match byte {
                b'A'..=b'Z' => Some(byte - b'A'),
                b'a'..=b'z' => Some(byte - b'a' + 26),
                b'0'..=b'9' => Some(byte - b'0' + 52),
                b'+' => Some(62),
                b'/' => Some(63),
                _ => None,
            }
        }
        let mut output = Vec::new();
        let mut bits = 0u32;
        let mut count = 0u8;
        for byte in input.bytes().filter(|byte| *byte != b'=') {
            bits = (bits << 6) | u32::from(digit(byte).unwrap());
            count += 6;
            if count >= 8 {
                count -= 8;
                output.push((bits >> count) as u8);
                bits &= (1u32 << count) - 1;
            }
        }
        output
    }

    #[test]
    fn invalid_endpoints_are_rejected_before_resolution() {
        let mut provider = TcpNetworkProvider::new();
        assert_eq!(
            provider.connect("", 80),
            Err(NetworkFailure::InvalidEndpoint)
        );
        assert_eq!(
            provider.connect("127.0.0.1", 0),
            Err(NetworkFailure::InvalidEndpoint)
        );
        assert_eq!(
            provider.connect("a\0b", 80),
            Err(NetworkFailure::InvalidEndpoint)
        );
        let long = "a".repeat(254);
        assert_eq!(
            provider.connect(&long, 80),
            Err(NetworkFailure::InvalidEndpoint)
        );
        assert_eq!(
            provider.recv(ProviderConnection::new(9), 1),
            Err(NetworkFailure::UnknownHandle)
        );
    }

    #[test]
    fn real_listener_accepts_and_settles_a_loopback_connection() {
        let reservation = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = reservation.local_addr().unwrap().port();
        drop(reservation);
        let mut provider = TcpNetworkProvider::new();
        let listener = provider.listen("127.0.0.1", port).unwrap();
        let client = std::thread::spawn(move || {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            stream.write_all(b"ping").unwrap();
        });
        let connection = provider.accept(listener).unwrap();
        assert_eq!(provider.recv(connection, 4), Ok(b"ping".to_vec()));
        assert_eq!(provider.close_listener(listener), Ok(()));
        provider.settle();
        client.join().unwrap();
    }

    #[test]
    fn tls_client_authenticates_name_and_transfers_over_loopback() {
        const ROOT: &str = "MIIDJzCCAg+gAwIBAgIUC3kI/KYpwSCFZIOpQLwZZv3fpIUwDQYJKoZIhvcNAQELBQAwGzEZMBcGA1UEAwwQU0VNQVBSQVggVGVzdCBDQTAeFw0yNjA5MDUxNDU3MTlaFw0zNjA5MDIxNDU3MTlaMBsxGTAXBgNVBAMMEFNFTUFQUkFYIFRlc3QgQ0EwggEiMA0GCSqGSIb3DQEBAQUAA4IBDwAwggEKAoIBAQCtxpzwCk3e4aRY3ozKBTi94gfLHe6yKDfDggOHGiwUGotJ9dVH8e4Hh82JamO+jH694HBmjlbGXF+BY7Gxv/Vz8Z7R9VqS1uND7J4V4pJABLL4H//k/c0WPMopTkQRmVyit34hTob14aL+hPq4DFOtH+FxXiUyPaJp6xP0UH7KTJpSBJfBlTAmJoBuMP7Ara05oozrVuLNzSDaUulGGkA5kUuv2GnPvQjTx8PG14GUfJt6okOD64JJSaoQCrraxyHIG8UmZgnHyoIq3UgFY9gj4haVW6ykKe+bkWVbwCOZcMAffzx+NKDodSahn3Qy2z0eDI0ARMtVFDE+ijtxlG/1AgMBAAGjYzBhMB0GA1UdDgQWBBT4Dg/tRse2xlFPUoKfa/7M5c40VjAfBgNVHSMEGDAWgBT4Dg/tRse2xlFPUoKfa/7M5c40VjAPBgNVHRMBAf8EBTADAQH/MA4GA1UdDwEB/wQEAwIBBjANBgkqhkiG9w0BAQsFAAOCAQEAmEWc71S2305pR9Ps29VDVdwOcVoetWsqEnCsAIHg0qfioQz3mznfxE3gOZ4gm03AOslf2sqq8ev02MnEuZWt7Y7xwstrTyo0EA4mWXzBTz0EX7Qp1PgV4MV7Lifp+Dv5ACDx75bgOziKx+u6VVvR0RoE1tUB3m3ihO7aT0HMXOBvElkuY7Ev+fR7lgSFOPGYV2IIBcfaro0dGJlixyBjP/TLGAr8S6buf0ZFCBKtMriXyfiqcQ8IPeLEOtFGxhrWKoNoRpkYwM5kut27vDkoc5UekFmU4EaGPl0cWEpoky5RMXgrA0hAzKEmgPnbIVplKwdoELQjon+MR1HA9txCeg==";
        const LEAF: &str = "MIIDSjCCAjKgAwIBAgIUK81c/KylyZTx6OJ/K9lJP7OLzBgwDQYJKoZIhvcNAQELBQAwGzEZMBcGA1UEAwwQU0VNQVBSQVggVGVzdCBDQTAeFw0yNjA5MDUxNDU3MTlaFw0zNjA5MDIxNDU3MTlaMBQxEjAQBgNVBAMMCWxvY2FsaG9zdDCCASIwDQYJKoZIhvcNAQEBBQADggEPADCCAQoCggEBAM6ibgX7OJCn5nsP0DH497ZCdsxQN23ifpv3ZWWNbKScZi4k5R0nZqJb/asrOa/vgc/An5YBYdsHV/9SqE7CVxhgCj+sYo6W2RfyDV8PF3fztxg+1Varrm0RcI4DaZN2N7fqdxZPvpIl//3n3J2G6J2d919ZPZpog0ahqlHjfvmIh1ESeS2XIu1T4dHlBvW1m3AgoFneNZDHDQs9ziuKte6KShv2I6rOzIRSC5vHM4YsDC64NANbheAV0L98rc/51A6jJxziKQtpFDhBHGvAhag3JkOUyLP7fiIPiHBI0Qxmh70EBj2EgUo5OqV1pNytbH4zBrKlyjQj+R2o8ReNpY8CAwEAAaOBjDCBiTAUBgNVHREEDTALgglsb2NhbGhvc3QwDAYDVR0TAQH/BAIwADAOBgNVHQ8BAf8EBAMCBaAwEwYDVR0lBAwwCgYIKwYBBQUHAwEwHQYDVR0OBBYEFD69svZnO8+sMQfesN19Zk40CBU8MB8GA1UdIwQYMBaAFPgOD+1Gx7bGUU9Sgp9r/szlzjRWMA0GCSqGSIb3DQEBCwUAA4IBAQAwcYsnw9zK+9lMrIN6zSxry26FFIjOP/ZRXSeloNPA2Fd2p+16b7RoHL+tcn4P4NMCKsz2Y+faX6lzSzIi0lydRsM8rH3xY4/Y8UDoLyC6zDQXpZNbEyWQALgKoZjV8l4XEbtmhLx++h2wArD/eEneBW3aCL8QzNgTU6gyobp1y6AqxQPnl+2SpBlFtpnoz0W3CCOGc0UiaobxBNTYydtY37vGQPLs32drQ2E0o9RfD+4/MTTkS380fXI4pEW4XOm/AofuMwVz1zkWXY/CzYp+1czf7/sOLDTsuwt0/QJFhK3IGSBL1wH3lU8BUHC6LMysilY3Eujo+Ya7dHAyM0lb";
        const LEAF_KEY: &str = "MIIEvAIBADANBgkqhkiG9w0BAQEFAASCBKYwggSiAgEAAoIBAQDOom4F+ziQp+Z7D9Ax+Pe2QnbMUDdt4n6b92VljWyknGYuJOUdJ2aiW/2rKzmv74HPwJ+WAWHbB1f/UqhOwlcYYAo/rGKOltkX8g1fDxd387cYPtVWq65tEXCOA2mTdje36ncWT76SJf/959ydhuidnfdfWT2aaINGoapR4375iIdREnktlyLtU+HR5Qb1tZtwIKBZ3jWQxw0LPc4rirXuikob9iOqzsyEUgubxzOGLAwuuDQDW4XgFdC/fK3P+dQOoycc4ikLaRQ4QRxrwIWoNyZDlMiz+34iD4hwSNEMZoe9BAY9hIFKOTqldaTcrWx+Mwaypco0I/kdqPEXjaWPAgMBAAECggEAS9lKyq5HOq4vB8Aru5Q4lXH7Oo89cXwA3o5m7WqG1TvFtC193oA+h919lW3F/KNNgq2hxsXWHjipYAL+3f4vSzbBvFKyUMXlhYknyFt5UWIoNOGnnOtjGQ0cRDzTbbooxL1vnkSCXxJMz+5iyH4jd+vqyFixKLMxcOVZ6Do6OyzuFK2hq1dp2R+fk0TVyQAFTtqSVC5DR/dxzX+mIkkzJWJvfsTnlBZ19j9q8ft0XnOfEpHDSfxzoOXx1SdF+CvA15kjmWVUQbHTMgcPni90NhomPgdlhqXfHx+N+ar3GJO9+GJ8QGhwPXGRGpa81lkQZMTb0Q+rsbqws3Xvl1Nz4QKBgQDtKB7jWevWtakv6k8i6HVe4iGxBwYAHUKe8IrMZt5HQ0gs4iBU6kwZtgW9c02VeHYHnSf/oEF/2OnXpxyQjiHR5LkcZ87lnuivX0bZo8Ijt1dXfczQFZA/zCfpuoTHSQKD8Mw5MbrQ1XrRZaYZMlZ6f0OBPMN8P1657nVwCg3RIQKBgQDfDXj8HqC2blafwwb2dUvKQSH7J4biz7QFl/ZTCJyEu8SSLNJRnKyrIC5mewdJFM3CT9eqIklNkrxbIqd0URy0i512cVIjQmGTtaD0c3S361N9MStlKwsrCtj7Oy4qBdlq/lG03pMubWntRdXnm6e+l+KG6fZ+h+W5y6MEXLWwrwKBgHsfISoXPQEzPqrJklwlIwonjCZD5zGX/0ZUyzpjDXMh0w66Nt7e5LNUdJZujhDTgTNiu6lSoa6mBoEXGRVTNOurOw8sNZWwckzZwgarpda1EHszrGk7SLBWZUJKuzRbCxtEoEHxN3PD4QdlJl5ea9ccywcFbNfMbnlI+183WQUBAoGAVyqBrC0f6wsFiRuC/g9qldiMOgUBXmOC22i+V0aXO/vQ3rrrWf9bLui9mUjc2P9rRVNEWXVaphkAyLCrNfZ4vEmPOHkieyr2zO1+v+japQEuuE7dwYRnseNkVhGTgdKVW42VSpRseglCCvpulDss+3uJh+WocVwUN15QD2VXj3sCgYAyP2FCNPdfg1r2LcNMn06gwnLz+NHn4HK1PNjrRTQgrKYG9xf8gvM0HgoSdR1mfDjdPqgPMdLFG23jmpOG23waokgIsBl88SGdaCVJ/+Ti4WFHhKkhRwgmNX/4se+JsD5nSGaBwkrZ6uyLs+W39hFa0MQzDdRCQjsuuRWFsn7YpA==";
        let cert = rustls::pki_types::CertificateDer::from(decode64(LEAF));
        let key = rustls::pki_types::PrivatePkcs8KeyDer::from(decode64(LEAF_KEY));
        let crypto = || Arc::new(crate::https_client::ring_provider());
        let server_config = rustls::ServerConfig::builder_with_provider(crypto())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert.clone()], key.into())
            .unwrap();
        let mut roots = rustls::RootCertStore::empty();
        roots
            .add(rustls::pki_types::CertificateDer::from(decode64(ROOT)))
            .unwrap();
        let client_config = rustls::ClientConfig::builder_with_provider(crypto())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (socket, _) = listener.accept().unwrap();
            let connection = rustls::ServerConnection::new(Arc::new(server_config)).unwrap();
            let mut stream = rustls::StreamOwned::new(connection, socket);
            let mut input = [0u8; 4];
            stream.read_exact(&mut input).unwrap();
            assert_eq!(&input, b"ping");
            stream.write_all(b"pong").unwrap();
            stream.flush().unwrap();
        });
        let mut provider = TcpNetworkProvider::with_tls_config(Arc::new(client_config.clone()));
        let connection = provider.connect_tls("localhost", port).unwrap();
        assert_eq!(provider.send(connection, b"ping"), Ok(4));
        assert_eq!(provider.recv(connection, 4), Ok(b"pong".to_vec()));
        provider.settle();
        server.join().unwrap();

        let https_listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let https_port = https_listener.local_addr().unwrap().port();
        let https_cert = rustls::pki_types::CertificateDer::from(decode64(LEAF));
        let https_key = rustls::pki_types::PrivatePkcs8KeyDer::from(decode64(LEAF_KEY));
        let https_server_config = rustls::ServerConfig::builder_with_provider(crypto())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![https_cert], https_key.into())
            .unwrap();
        let https_server = std::thread::spawn(move || {
            let (socket, _) = https_listener.accept().unwrap();
            let connection = rustls::ServerConnection::new(Arc::new(https_server_config)).unwrap();
            let mut stream = rustls::StreamOwned::new(connection, socket);
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") {
                stream.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            assert!(request.starts_with(b"GET / HTTP/1.1\r\n"));
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
                .unwrap();
            stream.flush().unwrap();
        });
        let mut https_provider = TcpNetworkProvider::with_tls_config(Arc::new(client_config));
        let response = https_provider
            .https_get(&format!("https://localhost:{https_port}/"), 1024)
            .unwrap();
        assert!(response.starts_with(b"HTTP/1.1 200 semaprax\r\n"));
        assert!(response.ends_with(b"\r\n\r\nok"));
        https_server.join().unwrap();

        let server_cert = rustls::pki_types::CertificateDer::from(decode64(LEAF));
        let server_key = rustls::pki_types::PrivatePkcs8KeyDer::from(decode64(LEAF_KEY));
        let server_config = rustls::ServerConfig::builder_with_provider(crypto())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![server_cert], server_key.into())
            .unwrap();
        let mut server_roots = rustls::RootCertStore::empty();
        server_roots
            .add(rustls::pki_types::CertificateDer::from(decode64(ROOT)))
            .unwrap();
        let server_client_config = rustls::ClientConfig::builder_with_provider(crypto())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(server_roots)
            .with_no_client_auth();
        let reservation = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let server_port = reservation.local_addr().unwrap().port();
        drop(reservation);
        let mut server_provider = TcpNetworkProvider::with_tls_configs(
            Arc::new(server_client_config.clone()),
            Arc::new(server_config),
        );
        let server_listener = server_provider.listen("127.0.0.1", server_port).unwrap();
        let tls_client = std::thread::spawn(move || {
            let socket = TcpStream::connect(("127.0.0.1", server_port)).unwrap();
            let name = rustls::pki_types::ServerName::try_from("localhost").unwrap();
            let connection =
                rustls::ClientConnection::new(Arc::new(server_client_config), name).unwrap();
            let mut stream = rustls::StreamOwned::new(connection, socket);
            stream.write_all(b"ping").unwrap();
            stream.flush().unwrap();
            let mut output = [0u8; 4];
            stream.read_exact(&mut output).unwrap();
            assert_eq!(&output, b"pong");
        });
        let accepted = server_provider.accept_tls(server_listener).unwrap();
        let received = server_provider.recv(accepted, 4);
        assert_eq!(received, Ok(b"ping".to_vec()), "server TLS receive failed");
        assert_eq!(server_provider.send(accepted, b"pong"), Ok(4));
        server_provider.settle();
        tls_client.join().unwrap();
    }

    /// The DER-bytes builders behind server-side TLS for a host that holds
    /// only raw certificate/key bytes (never a filesystem path, never
    /// `rustls` itself): the same private test root/leaf as the sibling
    /// success case, driven through `server_tls_config_from_der` and
    /// `client_tls_config_trusting` instead of a hand-built `rustls` config.
    #[test]
    fn der_bytes_builders_round_trip_and_reject_garbage() {
        // Test-only self-signed certificate/key material (`CN=localhost`,
        // issued by a private test CA), the same fixture the sibling test
        // above carries. It authenticates no production identity.
        const ROOT: &str = "MIIDJzCCAg+gAwIBAgIUC3kI/KYpwSCFZIOpQLwZZv3fpIUwDQYJKoZIhvcNAQELBQAwGzEZMBcGA1UEAwwQU0VNQVBSQVggVGVzdCBDQTAeFw0yNjA5MDUxNDU3MTlaFw0zNjA5MDIxNDU3MTlaMBsxGTAXBgNVBAMMEFNFTUFQUkFYIFRlc3QgQ0EwggEiMA0GCSqGSIb3DQEBAQUAA4IBDwAwggEKAoIBAQCtxpzwCk3e4aRY3ozKBTi94gfLHe6yKDfDggOHGiwUGotJ9dVH8e4Hh82JamO+jH694HBmjlbGXF+BY7Gxv/Vz8Z7R9VqS1uND7J4V4pJABLL4H//k/c0WPMopTkQRmVyit34hTob14aL+hPq4DFOtH+FxXiUyPaJp6xP0UH7KTJpSBJfBlTAmJoBuMP7Ara05oozrVuLNzSDaUulGGkA5kUuv2GnPvQjTx8PG14GUfJt6okOD64JJSaoQCrraxyHIG8UmZgnHyoIq3UgFY9gj4haVW6ykKe+bkWVbwCOZcMAffzx+NKDodSahn3Qy2z0eDI0ARMtVFDE+ijtxlG/1AgMBAAGjYzBhMB0GA1UdDgQWBBT4Dg/tRse2xlFPUoKfa/7M5c40VjAfBgNVHSMEGDAWgBT4Dg/tRse2xlFPUoKfa/7M5c40VjAPBgNVHRMBAf8EBTADAQH/MA4GA1UdDwEB/wQEAwIBBjANBgkqhkiG9w0BAQsFAAOCAQEAmEWc71S2305pR9Ps29VDVdwOcVoetWsqEnCsAIHg0qfioQz3mznfxE3gOZ4gm03AOslf2sqq8ev02MnEuZWt7Y7xwstrTyo0EA4mWXzBTz0EX7Qp1PgV4MV7Lifp+Dv5ACDx75bgOziKx+u6VVvR0RoE1tUB3m3ihO7aT0HMXOBvElkuY7Ev+fR7lgSFOPGYV2IIBcfaro0dGJlixyBjP/TLGAr8S6buf0ZFCBKtMriXyfiqcQ8IPeLEOtFGxhrWKoNoRpkYwM5kut27vDkoc5UekFmU4EaGPl0cWEpoky5RMXgrA0hAzKEmgPnbIVplKwdoELQjon+MR1HA9txCeg==";
        const LEAF: &str = "MIIDSjCCAjKgAwIBAgIUK81c/KylyZTx6OJ/K9lJP7OLzBgwDQYJKoZIhvcNAQELBQAwGzEZMBcGA1UEAwwQU0VNQVBSQVggVGVzdCBDQTAeFw0yNjA5MDUxNDU3MTlaFw0zNjA5MDIxNDU3MTlaMBQxEjAQBgNVBAMMCWxvY2FsaG9zdDCCASIwDQYJKoZIhvcNAQEBBQADggEPADCCAQoCggEBAM6ibgX7OJCn5nsP0DH497ZCdsxQN23ifpv3ZWWNbKScZi4k5R0nZqJb/asrOa/vgc/An5YBYdsHV/9SqE7CVxhgCj+sYo6W2RfyDV8PF3fztxg+1Varrm0RcI4DaZN2N7fqdxZPvpIl//3n3J2G6J2d919ZPZpog0ahqlHjfvmIh1ESeS2XIu1T4dHlBvW1m3AgoFneNZDHDQs9ziuKte6KShv2I6rOzIRSC5vHM4YsDC64NANbheAV0L98rc/51A6jJxziKQtpFDhBHGvAhag3JkOUyLP7fiIPiHBI0Qxmh70EBj2EgUo5OqV1pNytbH4zBrKlyjQj+R2o8ReNpY8CAwEAAaOBjDCBiTAUBgNVHREEDTALgglsb2NhbGhvc3QwDAYDVR0TAQH/BAIwADAOBgNVHQ8BAf8EBAMCBaAwEwYDVR0lBAwwCgYIKwYBBQUHAwEwHQYDVR0OBBYEFD69svZnO8+sMQfesN19Zk40CBU8MB8GA1UdIwQYMBaAFPgOD+1Gx7bGUU9Sgp9r/szlzjRWMA0GCSqGSIb3DQEBCwUAA4IBAQAwcYsnw9zK+9lMrIN6zSxry26FFIjOP/ZRXSeloNPA2Fd2p+16b7RoHL+tcn4P4NMCKsz2Y+faX6lzSzIi0lydRsM8rH3xY4/Y8UDoLyC6zDQXpZNbEyWQALgKoZjV8l4XEbtmhLx++h2wArD/eEneBW3aCL8QzNgTU6gyobp1y6AqxQPnl+2SpBlFtpnoz0W3CCOGc0UiaobxBNTYydtY37vGQPLs32drQ2E0o9RfD+4/MTTkS380fXI4pEW4XOm/AofuMwVz1zkWXY/CzYp+1czf7/sOLDTsuwt0/QJFhK3IGSBL1wH3lU8BUHC6LMysilY3Eujo+Ya7dHAyM0lb";
        const LEAF_KEY: &str = "MIIEvAIBADANBgkqhkiG9w0BAQEFAASCBKYwggSiAgEAAoIBAQDOom4F+ziQp+Z7D9Ax+Pe2QnbMUDdt4n6b92VljWyknGYuJOUdJ2aiW/2rKzmv74HPwJ+WAWHbB1f/UqhOwlcYYAo/rGKOltkX8g1fDxd387cYPtVWq65tEXCOA2mTdje36ncWT76SJf/959ydhuidnfdfWT2aaINGoapR4375iIdREnktlyLtU+HR5Qb1tZtwIKBZ3jWQxw0LPc4rirXuikob9iOqzsyEUgubxzOGLAwuuDQDW4XgFdC/fK3P+dQOoycc4ikLaRQ4QRxrwIWoNyZDlMiz+34iD4hwSNEMZoe9BAY9hIFKOTqldaTcrWx+Mwaypco0I/kdqPEXjaWPAgMBAAECggEAS9lKyq5HOq4vB8Aru5Q4lXH7Oo89cXwA3o5m7WqG1TvFtC193oA+h919lW3F/KNNgq2hxsXWHjipYAL+3f4vSzbBvFKyUMXlhYknyFt5UWIoNOGnnOtjGQ0cRDzTbbooxL1vnkSCXxJMz+5iyH4jd+vqyFixKLMxcOVZ6Do6OyzuFK2hq1dp2R+fk0TVyQAFTtqSVC5DR/dxzX+mIkkzJWJvfsTnlBZ19j9q8ft0XnOfEpHDSfxzoOXx1SdF+CvA15kjmWVUQbHTMgcPni90NhomPgdlhqXfHx+N+ar3GJO9+GJ8QGhwPXGRGpa81lkQZMTb0Q+rsbqws3Xvl1Nz4QKBgQDtKB7jWevWtakv6k8i6HVe4iGxBwYAHUKe8IrMZt5HQ0gs4iBU6kwZtgW9c02VeHYHnSf/oEF/2OnXpxyQjiHR5LkcZ87lnuivX0bZo8Ijt1dXfczQFZA/zCfpuoTHSQKD8Mw5MbrQ1XrRZaYZMlZ6f0OBPMN8P1657nVwCg3RIQKBgQDfDXj8HqC2blafwwb2dUvKQSH7J4biz7QFl/ZTCJyEu8SSLNJRnKyrIC5mewdJFM3CT9eqIklNkrxbIqd0URy0i512cVIjQmGTtaD0c3S361N9MStlKwsrCtj7Oy4qBdlq/lG03pMubWntRdXnm6e+l+KG6fZ+h+W5y6MEXLWwrwKBgHsfISoXPQEzPqrJklwlIwonjCZD5zGX/0ZUyzpjDXMh0w66Nt7e5LNUdJZujhDTgTNiu6lSoa6mBoEXGRVTNOurOw8sNZWwckzZwgarpda1EHszrGk7SLBWZUJKuzRbCxtEoEHxN3PD4QdlJl5ea9ccywcFbNfMbnlI+183WQUBAoGAVyqBrC0f6wsFiRuC/g9qldiMOgUBXmOC22i+V0aXO/vQ3rrrWf9bLui9mUjc2P9rRVNEWXVaphkAyLCrNfZ4vEmPOHkieyr2zO1+v+japQEuuE7dwYRnseNkVhGTgdKVW42VSpRseglCCvpulDss+3uJh+WocVwUN15QD2VXj3sCgYAyP2FCNPdfg1r2LcNMn06gwnLz+NHn4HK1PNjrRTQgrKYG9xf8gvM0HgoSdR1mfDjdPqgPMdLFG23jmpOG23waokgIsBl88SGdaCVJ/+Ti4WFHhKkhRwgmNX/4se+JsD5nSGaBwkrZ6uyLs+W39hFa0MQzDdRCQjsuuRWFsn7YpA==";

        let server_config = server_tls_config_from_der(decode64(LEAF), decode64(LEAF_KEY)).unwrap();
        let client_config = client_tls_config_trusting(decode64(ROOT)).unwrap();

        let reservation = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = reservation.local_addr().unwrap().port();
        drop(reservation);
        let mut server_provider = TcpNetworkProvider::with_server_tls_config(server_config);
        let server_listener = server_provider.listen("127.0.0.1", port).unwrap();

        let mut client_provider = TcpNetworkProvider::with_tls_config(client_config);
        let client = std::thread::spawn(move || {
            let connection = client_provider.connect_tls("localhost", port).unwrap();
            assert_eq!(client_provider.send(connection, b"ping"), Ok(4));
            assert_eq!(client_provider.recv(connection, 4), Ok(b"pong".to_vec()));
            client_provider.settle();
        });
        let accepted = server_provider.accept_tls(server_listener).unwrap();
        assert_eq!(server_provider.recv(accepted, 4), Ok(b"ping".to_vec()));
        assert_eq!(server_provider.send(accepted, b"pong"), Ok(4));
        server_provider.settle();
        client.join().unwrap();

        assert!(matches!(
            server_tls_config_from_der(vec![1, 2, 3], vec![4, 5, 6]),
            Err(ServerTlsConfigFailure::InvalidCertificateOrKey)
        ));
        assert!(matches!(
            client_tls_config_trusting(vec![1, 2, 3]),
            Err(ClientTlsConfigFailure::InvalidCertificate)
        ));
    }
}
