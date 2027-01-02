use super::*;
use crate::reference_service::serve::{listen_loopback, LOOPBACK_HOST};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

fn listener() -> (TcpNetworkProvider, ProviderListener, u16) {
    let port = TcpListener::bind((LOOPBACK_HOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut provider = TcpNetworkProvider::new();
    let listener = listen_loopback(&mut provider, port).unwrap();
    (provider, listener, port)
}

fn connect(port: u16) -> TcpStream {
    let peer = TcpStream::connect((LOOPBACK_HOST, port)).unwrap();
    peer.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    peer
}

fn request(port: u16, path: &str) -> TcpStream {
    let mut peer = connect(port);
    write!(peer, "GET /{path} HTTP/1.1\r\nHost: local\r\n\r\n").unwrap();
    peer
}

fn response(mut peer: TcpStream) -> String {
    let mut bytes = String::new();
    peer.read_to_string(&mut bytes).unwrap();
    bytes
}

#[test]
fn two_handlers_overlap_and_the_fourth_peer_gets_no_grant() {
    let (provider, listener, port) = listener();
    let stop = AtomicBool::new(false);
    let (entered, calls) = mpsc::channel();
    let handle = move |exchange: HttpExchange, budget: RequestBudget| {
        let (release, gate) = mpsc::channel();
        entered.send((exchange.target.clone(), release)).unwrap();
        gate.recv_timeout(Duration::from_secs(4))
            .expect("missing rendezvous");
        assert!(!budget.expired());
        PendingResponse {
            status: 200,
            body: exchange.target,
        }
    };
    let owner = || {
        let next = |path| {
            let (target, release) = calls.recv_timeout(Duration::from_secs(3)).unwrap();
            assert_eq!(target, path);
            release
        };
        let a = request(port, "a");
        let first = next("/a");
        let b = request(port, "b");
        let second = next("/b");
        // Both workers are waiting for our release. No worker can take C.
        let c = request(port, "c");
        let mut excess = connect(port);
        match excess.read(&mut [0]) {
            Ok(0) => {}
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {}
            result => panic!("overload must close before framing: {result:?}"),
        }
        second.send(()).unwrap();
        assert!(response(b).ends_with("/b"));
        next("/c").send(()).unwrap();
        first.send(()).unwrap();
        assert!(response(c).ends_with("/c"));
        assert!(response(a).ends_with("/a"));
        assert!(calls.try_recv().is_err());
        stop.store(true, Ordering::Release);
    };
    let limits = PoolLimits::new(2, 1, 10000, 1000).unwrap();
    run(provider, listener, limits, &stop, || {}, handle, owner).unwrap();
}

#[test]
fn interrupted_startup_drops_listener_and_joins_every_worker() {
    for stopped in [true, false] {
        let (provider, listener, port) = listener();
        let stop = AtomicBool::new(stopped);
        let ready = || {
            assert!(!stopped);
            stop.store(true, Ordering::Release);
        };
        run(
            provider,
            listener,
            PoolLimits::new(2, 1, 500, 300).unwrap(),
            &stop,
            ready,
            |_, _| panic!("unexpected admission"),
            || {},
        )
        .unwrap();
        let _restart = TcpListener::bind((LOOPBACK_HOST, port)).unwrap();
    }
}

#[test]
fn queued_request_uses_the_original_deadline() {
    let (provider, listener, port) = listener();
    let stop = AtomicBool::new(false);
    let (entered, calls) = mpsc::channel();
    let handle = move |exchange: HttpExchange, budget: RequestBudget| {
        let (release, gate) = mpsc::channel();
        entered.send((exchange.target.clone(), release)).unwrap();
        gate.recv_timeout(Duration::from_secs(4)).unwrap();
        assert!(budget.expired());
        PendingResponse {
            status: 200,
            body: "too late".into(),
        }
    };
    let owner = || {
        let first = request(port, "running");
        let (_, gate) = calls.recv_timeout(Duration::from_secs(2)).unwrap();
        let mut queued = request(port, "must-never-start");
        assert!(response(first).is_empty());
        match queued.read(&mut [0]) {
            Ok(0) => {}
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {}
            result => panic!("queued peer did not expire: {result:?}"),
        }
        gate.send(()).unwrap();
        stop.store(true, Ordering::Release);
    };
    run(
        provider,
        listener,
        PoolLimits::new(1, 1, 250, 500).unwrap(),
        &stop,
        || {},
        handle,
        owner,
    )
    .unwrap();
    assert!(calls.try_recv().is_err());
}
