//! Transfer an already accepted peer to one host worker before handshaking.
//! The listener retains its policy. There is no plaintext accessor.
use super::{
    Deadline, DeadlinePolicy, DeadlineSocket, NetworkFailure, ProviderConnection, ProviderListener,
    Shutdown, TcpNetworkProvider, TcpStream, TransportStream,
};
use std::sync::Arc;

/// One non-clonable admission, with the listener's mandatory TLS policy and
/// a deadline that charges queue residence, handshake, reads and writes.
pub struct PendingPeer {
    socket: TcpStream,
    server: Option<Arc<rustls::ServerConfig>>,
    deadline: Deadline,
}

/// Cancellation authority for just this connection, without read/write access.
pub struct PeerInterrupt(TcpStream);

impl PeerInterrupt {
    /// Wake a blocked read, handshake or send. Safe to repeat after close.
    pub fn interrupt(&self) {
        let _ = self.0.shutdown(Shutdown::Both);
    }
}

impl TcpNetworkProvider {
    /// Retain shutdown authority for one live connection. The handle remains
    /// bound to the same socket across close and worker reuse.
    pub fn peer_interrupt(
        &mut self,
        peer: ProviderConnection,
    ) -> Result<PeerInterrupt, NetworkFailure> {
        self.stream_mut(peer)?
            .socket()
            .try_clone()
            .map(PeerInterrupt)
            .map_err(|_| NetworkFailure::TransferFailed)
    }

    /// Take only a socket already reserved by a successful `wait_listener`.
    /// Never wait for another connection and never copy any outbound grants.
    pub fn take_waiting_peer(
        &mut self,
        listener: ProviderListener,
        policy: &DeadlinePolicy,
    ) -> Result<(PendingPeer, PeerInterrupt), NetworkFailure> {
        if self.invocation.is_some() {
            return Err(NetworkFailure::AuthorityDenied);
        }
        let socket = self
            .waiting
            .remove(&listener.token())
            .ok_or(NetworkFailure::UnknownHandle)?;
        let interrupt = socket
            .try_clone()
            .map_err(|_| NetworkFailure::AcceptFailed)?;
        Ok((
            PendingPeer {
                socket,
                server: self.server_tls_config.clone(),
                deadline: policy.start(),
            },
            PeerInterrupt(interrupt),
        ))
    }
}

impl PendingPeer {
    /// Install in an idle worker. The worker must settle before reuse.
    pub fn open(
        self,
        worker: &mut TcpNetworkProvider,
    ) -> Result<ProviderConnection, NetworkFailure> {
        if worker.invocation.is_some() || !worker.streams.is_empty() || !worker.listeners.is_empty()
        {
            return Err(NetworkFailure::AuthorityDenied);
        }
        let Self {
            mut socket,
            server,
            deadline,
        } = self;
        if deadline.expired() {
            return Err(NetworkFailure::AcceptFailed);
        }
        socket
            .set_nonblocking(false)
            .map_err(|_| NetworkFailure::AcceptFailed)?;
        let stream = match server {
            Some(config) => {
                let mut connection =
                    rustls::ServerConnection::new(config).map_err(|_| NetworkFailure::TlsFailed)?;
                connection
                    .complete_io(&mut DeadlineSocket::new(&mut socket, &deadline))
                    .map_err(|_| NetworkFailure::TlsFailed)?;
                TransportStream::TlsServer(Box::new(connection), socket)
            }
            None => TransportStream::Tcp(socket),
        };
        if deadline.expired() {
            return Err(NetworkFailure::AcceptFailed);
        }
        let connection = worker.insert_stream(stream)?;
        worker.invocation = Some(deadline);
        Ok(connection)
    }
}
