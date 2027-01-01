//! Checked GET scopes and trusted host transport boundaries (#4151).
use semaprax::{hir, network_provider::HttpFailure, parse, structured_tasks::io::*};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    mpsc, Arc,
};
use std::time::{Duration, Instant};

const SOURCE: &str = include_str!("../../../examples/task-http.spx");
const REPLY: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";
fn resolve(source: &str) -> hir::ResolvedProgram {
    hir::resolve(&parse(source, "io.spx").unwrap()).unwrap()
}
fn limits() -> Limits {
    Limits {
        workers: 2,
        max_calls: 2,
        max_bytes: 256,
        max_steps: 100_000,
        timeout: Duration::from_secs(5),
        recorded_only: false,
    }
}
fn grants() -> Vec<Grant> {
    ["fast", "slow"]
        .into_iter()
        .map(|name| Grant {
            id: format!("io.{name}"),
            url: format!("https://example.test/{name}"),
            max: 128,
        })
        .collect()
}
fn children(sources: [Source; 2]) -> Vec<Child> {
    grants()
        .into_iter()
        .zip(sources)
        .map(|(grant, source)| Child {
            id: grant.id,
            url: grant.url,
            max: 128,
            source,
        })
        .collect()
}
fn reply() -> Source {
    Source::Recorded(Ok(REPLY.to_vec()))
}

#[derive(Default, Clone)]
struct Counts {
    starts: Arc<AtomicUsize>,
    settles: Arc<AtomicUsize>,
}
impl Counts {
    fn check(&self, starts: usize, settles: usize) {
        assert_eq!(self.starts.load(Ordering::SeqCst), starts);
        assert_eq!(self.settles.load(Ordering::SeqCst), settles);
    }
}
struct Probe(Counts, bool, bool);
impl Transport for Probe {
    fn get(&mut self, _: &str, _: usize, _: &Context<'_>) -> Result<Vec<u8>, HttpFailure> {
        self.0.starts.fetch_add(1, Ordering::SeqCst);
        if self.1 {
            panic!("get panic");
        }
        Err(HttpFailure::TransportFailed)
    }
    fn settle(&mut self) {
        self.0.settles.fetch_add(1, Ordering::SeqCst);
        if self.2 {
            panic!("settle panic");
        }
    }
}
fn probe(counts: &Counts, get: bool, settle: bool) -> Source {
    Source::Live(Box::new(Probe(counts.clone(), get, settle)))
}

#[test]
fn wrappers_grants_and_no_live_fallback() {
    let program = resolve(SOURCE);
    let batch = Batch::prepare(&program, "io.batch").unwrap();
    assert_eq!(
        Batch::prepare(&program, "io.fast").err().unwrap()[0].code,
        "SPX-H011"
    );
    let report = batch.run(
        &limits(),
        &grants(),
        children([reply(), reply()]),
        &Cancellation::new(),
    );
    assert_eq!(report.joined, Ok(true), "{report:?}");
    assert_eq!(
        report.outcomes.iter().map(|r| r.bytes).sum::<usize>(),
        2 * REPLY.len()
    );
    let counts = Counts::default();
    let mut budget = limits();
    budget.max_bytes = 128;
    budget.max_calls = 1;
    let report = batch.run(
        &budget,
        &grants()[1..],
        children([probe(&counts, false, false), reply()]),
        &Cancellation::new(),
    );
    assert_eq!(report.joined, Err(Failure::Denied));
    assert_eq!(report.outcomes[1].result, Ok(true));
    assert_eq!((report.reserved_calls, report.reserved_bytes), (1, 128));
    counts.check(0, 1);
    let marked =
        resolve(&SOURCE.replace("network.http }", "network.http, network.http.recorded }"));
    let batch = Batch::prepare(&marked, "io.batch").unwrap();
    let report = batch.run(
        &limits(),
        &grants(),
        children([probe(&counts, false, false), reply()]),
        &Cancellation::new(),
    );
    assert_eq!(report.outcomes[0].result, Err(Failure::Denied));
    assert_eq!(report.outcomes[1].result, Ok(true));
    counts.check(0, 2);
    let report = batch.run(
        &limits(),
        &grants(),
        children([Source::Recorded(Err(HttpFailure::TransportFailed)), reply()]),
        &Cancellation::new(),
    );
    assert_eq!(
        report.joined,
        Err(Failure::Http(HttpFailure::TransportFailed))
    );
    counts.check(0, 2);
}

#[test]
fn exact_settlement_and_sticky_failure() {
    let program = resolve(SOURCE);
    let batch = Batch::prepare(&program, "io.batch").unwrap();
    let counts = Counts::default();
    let report = batch.run(
        &limits(),
        &grants(),
        children([probe(&counts, false, true), probe(&counts, true, true)]),
        &Cancellation::new(),
    );
    assert_eq!(
        report.joined,
        Err(Failure::Http(HttpFailure::TransportFailed)),
        "{report:?}"
    );
    assert_eq!(report.outcomes[1].result, Err(Failure::Panicked));
    counts.check(2, 2);
    let cancel = Cancellation::new();
    cancel.cancel();
    let report = batch.run(
        &limits(),
        &grants(),
        children([probe(&counts, false, true), probe(&counts, false, false)]),
        &cancel,
    );
    assert_eq!(report.joined, Err(Failure::Cancelled));
    counts.check(2, 4);
    let mut budget = limits();
    budget.max_bytes = 128;
    let report = batch.run(
        &budget,
        &grants(),
        children([
            Source::Recorded(Ok(vec![0; 129])),
            probe(&counts, false, false),
        ]),
        &Cancellation::new(),
    );
    assert_eq!(report.outcomes[0].bytes, 129);
    assert_eq!(report.outcomes[0].result, Err(Failure::TooLarge));
    assert_eq!(report.outcomes[1].result, Err(Failure::Budget));
    counts.check(2, 5);
}

// The fixture maps each exact GET onto a preconnected loopback stream. No
// DNS, TLS endpoint or public HTTP service is involved. Both requests must
// arrive before the first can receive a response.
struct Loopback {
    stream: Option<TcpStream>,
    settled: mpsc::Sender<()>,
    counts: Counts,
}
impl Transport for Loopback {
    fn get(
        &mut self,
        url: &str,
        max: usize,
        context: &Context<'_>,
    ) -> Result<Vec<u8>, HttpFailure> {
        self.counts.starts.fetch_add(1, Ordering::SeqCst);
        let stream = self.stream.as_mut().unwrap();
        let failed = |_| HttpFailure::TransportFailed;
        stream
            .set_write_timeout(Some(
                context.remaining().ok_or(HttpFailure::TransportFailed)?,
            ))
            .map_err(failed)?;
        stream
            .write_all(if url.ends_with("/fast") { b"F" } else { b"S" })
            .map_err(failed)?;
        let mut reply = vec![0; max];
        let mut received = 0;
        loop {
            let time = context.remaining().ok_or(HttpFailure::TransportFailed)?;
            stream
                .set_read_timeout(Some(time.min(Duration::from_millis(5))))
                .map_err(failed)?;
            match stream.read(&mut reply[received..]) {
                Ok(0) => return Err(HttpFailure::TransportFailed),
                Ok(n) => {
                    received += n;
                    if received == REPLY.len() {
                        reply.truncate(received);
                        return Ok(reply);
                    }
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(_) => return Err(HttpFailure::TransportFailed),
            }
        }
    }
    fn settle(&mut self) {
        drop(self.stream.take());
        self.counts.settles.fetch_add(1, Ordering::SeqCst);
        let _ = self.settled.send(());
    }
}

fn pair() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (server, _) = listener.accept().unwrap();
    server
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    (client, server)
}

#[test]
fn loopback_overlaps_drains_and_releases_both_sockets() {
    let p = resolve(SOURCE);
    let batch = Batch::prepare(&p, "io.batch").unwrap();
    let cancel = Cancellation::new();
    let counts = Counts::default();
    let (tx, rx) = mpsc::channel();
    let (a, mut fast) = pair();
    let (b, mut slow) = pair();
    let children = children([a, b].map(|stream| {
        Source::Live(Box::new(Loopback {
            stream: Some(stream),
            counts: counts.clone(),
            settled: tx.clone(),
        }))
    }));
    let mut tag = [0u8; 1];
    let report = std::thread::scope(|s| {
        let token = &cancel;
        let worker = s.spawn(move || batch.run(&limits(), &grants(), children, token));
        fast.read_exact(&mut tag).unwrap();
        assert_eq!(tag, [b'F']);
        slow.read_exact(&mut tag).unwrap();
        assert_eq!(tag, [b'S']);
        counts.check(2, 0);
        fast.write_all(REPLY).unwrap();
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        counts.check(2, 1);
        // The first transport has settled. The second is still waiting.
        assert!(!worker.is_finished());
        let start = Instant::now();
        cancel.cancel();
        let report = worker.join().unwrap();
        assert_eq!(fast.read(&mut tag).unwrap(), 0);
        assert_eq!(slow.read(&mut tag).unwrap(), 0);
        eprintln!(
            "loopback cancellation through joined workers and both EOFs {:?}",
            start.elapsed()
        );
        assert!(start.elapsed() < Duration::from_secs(2));
        report
    });
    counts.check(2, 2);
    assert_eq!(report.outcomes[0].bytes, REPLY.len());
    assert_eq!(report.outcomes[1].result, Err(Failure::Cancelled));
    assert_eq!(report.joined, Err(Failure::Cancelled));
    assert_eq!(report.outcomes.iter().map(|r| r.calls).sum::<usize>(), 2);
}

#[test]
fn queued_request_shares_the_inflight_deadline() {
    let p = resolve(SOURCE);
    let batch = Batch::prepare(&p, "io.batch").unwrap();
    let counts = Counts::default();
    let (client, mut server) = pair();
    let (tx, _) = mpsc::channel();
    let first = Source::Live(Box::new(Loopback {
        stream: Some(client),
        counts: counts.clone(),
        settled: tx,
    }));
    let mut budget = limits();
    budget.workers = 1;
    budget.timeout = Duration::from_millis(250);
    let report = batch.run(
        &budget,
        &grants(),
        children([first, probe(&counts, false, false)]),
        &Cancellation::new(),
    );
    counts.check(1, 2);
    assert_eq!(report.joined, Err(Failure::Timeout));
    assert_eq!(report.outcomes[1].result, Err(Failure::Timeout));
    assert_eq!(report.outcomes[1].calls, 0);
    let mut observed = vec![];
    server.read_to_end(&mut observed).unwrap();
    assert_eq!(observed, b"F");
}

#[test]
fn http_scope_requires_uniform_signatures_and_rechecks_the_join() {
    use semaprax::{format, graph};
    let ast = parse(SOURCE, "io.spx").unwrap();
    let canonical = format::canonical(&ast);
    let parsed = parse(&canonical, "io.spx").unwrap();
    assert_eq!(format::canonical(&parsed), canonical);
    let g: serde_json::Value = serde_json::from_str(&graph::to_json(&parsed).unwrap()).unwrap();
    let node = g["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "io.batch")
        .unwrap();
    let scope = &node["task_scopes"][0];
    assert_eq!(scope["tasks"][1]["callee"], "io.slow");
    assert_eq!(scope["join"], scope["tasks"][0]["id"]);
    let source = SOURCE.replace("let b = slow();", "let b = pure_check();")
        + "\n@id(\"io.pure\") fn pure_check() -> bool { true }\n";
    let errors = hir::resolve(&parse(&source, "io.spx").unwrap()).unwrap_err();
    assert!(errors.iter().any(|e| e.code == "SPX-T398"), "{errors:?}");
    let mut p = resolve(&canonical);
    let f = p
        .functions
        .iter_mut()
        .find(|f| f.id.as_str() == "io.batch")
        .unwrap();
    let hir::ResolvedExprKind::Block { tail, .. } = &mut f.body.kind else {
        panic!()
    };
    let hir::ResolvedExprKind::Block { statements, .. } = &mut tail.kind else {
        panic!()
    };
    let hir::ResolvedStatement::Let { task, .. } = &mut statements[0] else {
        panic!()
    };
    *task = false;
    assert_eq!(
        Batch::prepare(&p, "io.batch").err().unwrap()[0].code,
        "SPX-H006"
    );
}
