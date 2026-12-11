use std::net::{SocketAddr, TcpListener, TcpStream};

/// A connected client's port is occupied, but it has no listener. Keep both
/// ends of the connection open while another client exercises refusal.
pub(crate) struct RefusedEndpoint {
    client: TcpStream,
    _peer: TcpStream,
}

impl RefusedEndpoint {
    pub(crate) fn address(&self) -> SocketAddr {
        self.client.local_addr().unwrap()
    }
}

pub(crate) fn reserve() -> RefusedEndpoint {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (peer, _) = listener.accept().unwrap();
    RefusedEndpoint {
        client,
        _peer: peer,
    }
}
