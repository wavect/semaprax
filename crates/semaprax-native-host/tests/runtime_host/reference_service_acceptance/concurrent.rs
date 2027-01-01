//! Bounded concurrent serving (`--workers`) against real server processes.
//!
//! Overlap is proven by rendezvous, not by timing: a stalled connection must
//! still be usable after an unrelated exchange has completed. A sandbox that
//! denies loopback sockets fails these tests rather than skipping them.
#![cfg(unix)]

use super::*;
use semaprax::network_provider::{server_tls_config_from_der, WaitState};
use semaprax_native_host::reference_service::mapping::PendingResponse;
use semaprax_native_host::reference_service::serve;

const CREDENTIALS: &str = r#"{"username":"alice","password":"correct horse 7"}"#;
/// Shorter than the 30-second request timeout these tests configure, so an
/// exit within it is due to the drain deadline, not an expiring request.
const DRAIN_BOUND: Duration = Duration::from_secs(25);

/// Send a whole request except its final byte, which is returned.
fn stall(port: u16, method: &str, target: &str, body: &str, token: &str) -> (TcpStream, u8) {
    let request = format!(
        "{method} {target} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\nAuthorization: Bearer {token}\r\n\r\n{body}",
        body.len()
    );
    let (last, head) = request.as_bytes().split_last().unwrap();
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("loopback connect");
    stream.set_read_timeout(Some(REQUEST_TIMEOUT)).unwrap();
    stream.set_write_timeout(Some(REQUEST_TIMEOUT)).unwrap();
    stream.write_all(head).unwrap();
    (stream, *last)
}

fn finish((mut stream, last): (TcpStream, u8)) -> String {
    stream.write_all(&[last]).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

fn health(port: u16) -> (String, u64) {
    let (status, body) = http(port, "GET", "/v1/health", "", None);
    assert_eq!(status, 200, "{body}");
    let rest = body.split("\"seq\":").nth(1).unwrap();
    let seq = rest.split([',', '}']).next().unwrap().parse().unwrap();
    (field(&body, "state").to_owned(), seq)
}

fn login(port: u16) -> String {
    let (status, body) = http(port, "POST", "/v1/login", CREDENTIALS, None);
    assert_eq!(status, 200, "{body}");
    field(&body, "token").to_owned()
}

/// Release two identical requests together; responses are ordered by status.
fn race(port: u16, target: &str, body: &str, token: Option<&str>) -> Vec<(u16, String)> {
    let barrier = std::sync::Barrier::new(2);
    let mut responses: Vec<_> = std::thread::scope(|scope| {
        let clients: Vec<_> = (0..2)
            .map(|_| {
                scope.spawn(|| {
                    barrier.wait();
                    http(port, "POST", target, body, token)
                })
            })
            .collect();
        clients
            .into_iter()
            .map(|client| client.join().unwrap())
            .collect()
    });
    responses.sort();
    responses
}

fn signal(server: &Server, signal: libc::c_int) {
    let pid = libc::pid_t::try_from(server.child.id()).unwrap();
    // SAFETY: `kill` takes plain integers, and the unreaped child owned by
    // `server` keeps this process ID from being reused.
    assert_eq!(unsafe { libc::kill(pid, signal) }, 0);
}

fn assert_drained(server: &mut Server) {
    let deadline = Instant::now() + DRAIN_BOUND;
    loop {
        if let Some(status) = server.child.try_wait().unwrap() {
            assert_eq!(status.code(), Some(0), "{status:?}");
            return;
        }
        assert!(Instant::now() < deadline, "drain deadline was not enforced");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_slow_request_does_not_block_health() {
    let workdir = Workdir::create("concurrent-slow");
    workdir.write_inputs();
    let limits = ["--workers", "2", "--request-timeout-ms", "30000"];
    let server = Server::spawn(&workdir, &limits);
    let slow = stall(server.port, "GET", "/v1/health", "", "unused");
    health(server.port);
    // A serial host would have had to abandon the slow request first.
    let response = finish(slow);
    assert!(response.starts_with("HTTP/1.1 200 "), "{response}");
}

#[test]
fn a_stalled_tls_handshake_blocks_neither_health_nor_drain() {
    let workdir = Workdir::create("concurrent-tls");
    workdir.write_inputs();
    workdir.write_tls_material();
    let mut args = TLS_ARGS.to_vec();
    args.extend(["--workers", "2", "--request-timeout-ms", "30000"]);
    args.extend(["--drain-timeout-ms", "1000"]);
    let mut server = Server::spawn(&workdir, &args);
    let mut stalled = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    // A handshake record header without the record it announces.
    stalled.write_all(&[0x16, 3, 1, 2, 0]).unwrap();

    let root = decode64(TLS_ROOT);
    let (status, body) = https(
        server.port,
        "localhost",
        root,
        "GET",
        "/v1/health",
        "",
        None,
    )
    .expect("health over TLS beside a stalled handshake");
    assert_eq!(status, 200, "{body}");

    // Still open and silent: health did not wait for this peer to be dropped.
    stalled
        .set_read_timeout(Some(Duration::from_millis(50)))
        .unwrap();
    let error = stalled
        .read(&mut [0; 1])
        .expect_err("stalled handshake must still be pending");
    assert!(
        matches!(
            error.kind(),
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
        ),
        "{error}"
    );
    signal(&server, libc::SIGINT);
    assert_drained(&mut server);
}

#[test]
fn conflicting_writes_commit_once_and_survive_restart() {
    let workdir = Workdir::create("concurrent-conflict");
    workdir.write_inputs();
    let limits = ["--workers", "4", "--request-timeout-ms", "30000"];
    let mut server = Server::spawn(&workdir, &limits);
    let port = server.port;

    let (_, before) = health(port);
    let raced = race(port, "/v1/register", CREDENTIALS, None);
    assert_eq!((raced[0].0, raced[1].0), (201, 409), "{raced:?}");
    assert_eq!(health(port).1, before + 1);

    let token = login(port);
    let job = r#"{"key":"job-1","desc":"task-1"}"#;
    let (status, body) = http(port, "POST", "/v1/jobs/enqueue", job, Some(&token));
    assert_eq!(status, 200, "{body}");
    let (_, before) = health(port);
    let raced = race(port, "/v1/jobs/1/complete", "", Some(&token));
    assert_eq!((raced[0].0, raced[1].0), (200, 409), "{raced:?}");
    let (digest, after) = health(port);
    assert_eq!(after, before + 1);
    assert_eq!(field(&raced[0].1, "state"), digest);
    let outbound = workdir.census("outbound");
    let markers = outbound.iter().filter(|name| name.ends_with(".marker"));
    assert_eq!(markers.count(), 1, "{outbound:?}");

    signal(&server, libc::SIGTERM);
    assert_drained(&mut server);

    let mut args = limits.to_vec();
    args.extend(["--state", digest.as_str()]);
    let restarted = Server::spawn(&workdir, &args);
    let port = restarted.port;
    assert_eq!(health(port), (digest.clone(), after));
    let (status, body) = http(port, "GET", "/v1/jobs/1", "", Some(&token));
    assert_eq!(status, 200, "{body}");
    assert_eq!(field(&body, "state"), "completed");
    let (status, body) = http(port, "POST", "/v1/jobs/1/complete", "", Some(&token));
    assert_eq!(status, 409, "{body}");
    assert_eq!(health(port), (digest, after));
    assert_eq!(workdir.census("outbound"), outbound);
    // The winning registration is the durable one.
    login(port);
}

#[test]
fn sigterm_settles_accepted_work_and_cancels_a_stalled_peer() {
    let workdir = Workdir::create("concurrent-drain");
    workdir.write_inputs();
    let mut args = vec!["--workers", "3", "--request-timeout-ms", "30000"];
    args.extend(["--drain-timeout-ms", "2000"]);
    let mut server = Server::spawn(&workdir, &args);
    let port = server.port;
    let (status, body) = http(port, "POST", "/v1/register", CREDENTIALS, None);
    assert_eq!(status, 201, "{body}");
    let token = login(port);

    let task = |title| stall(port, "POST", "/v1/tasks", title, &token);
    let accepted = task(r#"{"title":"accepted"}"#);
    let (mut stalled, last) = task(r#"{"title":"stalled"}"#);
    // Accepts are in connection order, so this exchange proves that both
    // earlier connections were admitted before the signal.
    let (_, before) = health(port);
    let snapshots = workdir.census("state").len();

    signal(&server, libc::SIGTERM);
    let response = finish(accepted);
    assert!(response.starts_with("HTTP/1.1 201 "), "{response}");
    let digest = field(&response, "state").to_owned();
    assert_drained(&mut server);

    // The cancelled peer got no success, and its late byte changes nothing.
    let _ = stalled.write_all(&[last]);
    let mut response = Vec::new();
    let _ = stalled.read_to_end(&mut response);
    assert!(!response.starts_with(b"HTTP/1.1 2"), "{response:?}");
    assert_eq!(workdir.census("state").len(), snapshots + 1);

    args.extend(["--state", digest.as_str()]);
    let restarted = Server::spawn(&workdir, &args);
    let port = restarted.port;
    assert_eq!(health(port), (digest.clone(), before + 1));
    let (status, body) = http(port, "GET", "/v1/tasks/1", "", Some(&token));
    assert_eq!(status, 200, "{body}");
    assert_eq!(field(&body, "title"), "accepted");
    let (status, body) = http(port, "GET", "/v1/tasks/2", "", Some(&token));
    assert_eq!(status, 404, "{body}");
}

/// A loopback TLS provider that reports each request and then withholds its
/// response until released. Dropping `release` frees a held request and ends
/// the thread, including when a test panics.
struct StalledProvider {
    port: u16,
    received: mpsc::Receiver<serve::HttpExchange>,
    release: mpsc::SyncSender<()>,
    worker: std::thread::JoinHandle<usize>,
}

impl StalledProvider {
    fn spawn() -> Self {
        let port = free_port();
        let (ready, listening) = mpsc::sync_channel(1);
        let (record, received) = mpsc::sync_channel(4);
        let (release, released) = mpsc::sync_channel::<()>(1);
        let worker = std::thread::spawn(move || {
            let config = server_tls_config_from_der(decode64(TLS_LEAF), decode64(TLS_LEAF_KEY))
                .expect("provider fixture certificate is valid");
            let mut provider = TcpNetworkProvider::with_server_tls_config(config);
            let listener = serve::listen_loopback(&mut provider, port).expect("bind provider");
            ready.send(()).unwrap();
            let mut handler = |exchange: &serve::HttpExchange| {
                let _ = record.try_send(exchange.clone());
                let _ = released.recv_timeout(REQUEST_TIMEOUT);
                PendingResponse {
                    status: 200,
                    body: "{}".to_owned(),
                }
            };
            // Count connections, not parsed requests: even an attempt that
            // never finishes its handshake is a dispatch.
            let mut connections = 0;
            loop {
                let closing = matches!(released.try_recv(), Err(mpsc::TryRecvError::Disconnected));
                // Waiting first gives each handshake a fresh deadline rather
                // than what an idle accept has left.
                match provider.wait_listener(listener, 50) {
                    Ok(WaitState::Readable) => {
                        connections += 1;
                        serve::serve_one_tls(&mut provider, listener, &mut handler);
                    }
                    _ if closing => break,
                    _ => {}
                }
            }
            provider.settle();
            connections
        });
        listening
            .recv_timeout(REQUEST_TIMEOUT)
            .expect("provider is listening");
        Self {
            port,
            received,
            release,
            worker,
        }
    }

    /// Returns once the completion request has arrived and is being held.
    fn wait_for_delivery(&self) {
        let request = self
            .received
            .recv_timeout(REQUEST_TIMEOUT)
            .expect("completion reached the provider");
        assert_eq!(
            (request.method.as_str(), request.target.as_str()),
            ("POST", "/v1/events")
        );
        let identity = request
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
            .map(|(_, value)| value.as_str());
        assert_eq!(identity, Some("completion"));
        let body = String::from_utf8(request.body).unwrap();
        assert!(body.contains(r#""job_id":1"#), "{body}");
    }

    /// Stop the provider and return how many connections it ever received.
    fn finish(self) -> usize {
        drop(self.release);
        self.worker.join().expect("provider thread")
    }
}

/// Register, log in and enqueue job 1, returning the session token.
fn pending_job(port: u16) -> String {
    let (status, body) = http(port, "POST", "/v1/register", CREDENTIALS, None);
    assert_eq!(status, 201, "{body}");
    let token = login(port);
    let job = r#"{"key":"job-1","desc":"task-1"}"#;
    let (status, body) = http(port, "POST", "/v1/jobs/enqueue", job, Some(&token));
    assert_eq!(status, 200, "{body}");
    token
}

/// Send a whole completion of job 1 without waiting for its response.
fn start_completion(port: u16, token: &str) -> TcpStream {
    let (mut stream, last) = stall(port, "POST", "/v1/jobs/1/complete", "", token);
    stream.write_all(&[last]).unwrap();
    stream
}

#[test]
fn a_stalled_delivery_blocks_no_unrelated_write_and_settles_once() {
    let provider = StalledProvider::spawn();
    let workdir = Workdir::create("concurrent-delivery");
    workdir.write_inputs_with_telemetry_origin(&format!("https://localhost:{}", provider.port));
    workdir.write_telemetry_root_material();
    let mut args = TELEMETRY_ROOT_ARGS.to_vec();
    args.extend(["--workers", "2", "--request-timeout-ms", "30000"]);
    let server = Server::spawn(&workdir, &args);
    let port = server.port;
    let token = pending_job(port);
    let (_, before) = health(port);

    let mut completion = start_completion(port, &token);
    provider.wait_for_delivery();
    // The provider answers only after `release`, so both exchanges overlap
    // the delivery. Keep this section short: the host abandons a delivery
    // after 10 seconds, which would fail the `delivered` assertion below.
    let task = r#"{"title":"unrelated"}"#;
    let (status, body) = http(port, "POST", "/v1/tasks", task, Some(&token));
    assert_eq!(status, 201, "{body}");
    let (status, body) = http(port, "POST", "/v1/jobs/1/complete", "", Some(&token));
    assert_eq!(status, 409, "{body}");
    provider.release.send(()).unwrap();

    let mut response = String::new();
    completion.read_to_string(&mut response).unwrap();
    assert!(response.starts_with("HTTP/1.1 200 "), "{response}");
    let webhook = field(&response, "webhook").to_owned();
    assert!(webhook.starts_with("delivered:sha256:"), "{response}");
    // The task and one completion committed; the refused completion did not.
    let (digest, after) = health(port);
    assert_eq!(after, before + 2);
    assert_eq!(field(&response, "state"), digest);
    drop(server);

    args.extend(["--state", digest.as_str()]);
    let restarted = Server::spawn(&workdir, &args);
    let port = restarted.port;
    let (status, body) = http(port, "GET", "/v1/tasks/1", "", Some(&token));
    assert_eq!(status, 200, "{body}");
    assert_eq!(field(&body, "title"), "unrelated");
    let (status, body) = http(port, "GET", "/v1/jobs/1", "", Some(&token));
    assert_eq!(status, 200, "{body}");
    assert_eq!(field(&body, "state"), "completed");
    assert_eq!(field(&body, "webhook"), webhook);
    assert_eq!(provider.finish(), 1, "exactly one dispatch");
}

#[cfg(all(
    feature = "system-sqlite",
    any(target_os = "linux", target_os = "macos")
))]
#[test]
fn a_delivery_stalled_through_drain_settles_uncertain_without_redispatch() {
    use std::os::unix::fs::PermissionsExt;

    /// Below the host's 10-second delivery deadline, so an exit within it is
    /// due to the 1-second drain deadline instead.
    const BEFORE_DELIVERY_DEADLINE: Duration = Duration::from_secs(8);

    let provider = StalledProvider::spawn();
    let workdir = Workdir::create("concurrent-drain-delivery");
    workdir.write_inputs_with_telemetry_origin(&format!("https://localhost:{}", provider.port));
    workdir.write_telemetry_root_material();
    let config = workdir.path("service.config.json");
    let sqlite = std::fs::read_to_string(&config)
        .unwrap()
        .replace("snapshot", "sqlite");
    std::fs::write(&config, sqlite).unwrap();
    let owner_only = std::fs::Permissions::from_mode(0o700);
    std::fs::set_permissions(workdir.path("state"), owner_only).unwrap();

    let mut args = TELEMETRY_ROOT_ARGS.to_vec();
    args.extend(["--workers", "2", "--request-timeout-ms", "30000"]);
    args.extend(["--drain-timeout-ms", "1000"]);
    args.extend(["--sqlite-database", "drain.sqlite"]);
    let mut first_args = args.clone();
    first_args.push("--sqlite-migrate");
    let mut server = Server::spawn(&workdir, &first_args);
    let token = pending_job(server.port);
    let (_, before) = health(server.port);

    let mut completion = start_completion(server.port, &token);
    provider.wait_for_delivery();
    // No shutdown has been requested yet. The drain budget cannot time
    // out an already established delivery during normal service.
    std::thread::sleep(Duration::from_millis(1250));
    assert_eq!(health(server.port).1, before);
    let held = Instant::now();
    signal(&server, libc::SIGTERM);
    assert_drained(&mut server);
    assert!(
        held.elapsed() < BEFORE_DELIVERY_DEADLINE,
        "the drain deadline did not end the delivery"
    );
    // The client may see the uncertain settlement or a closed connection,
    // but never a delivery the provider did not acknowledge.
    let mut response = Vec::new();
    let _ = completion.read_to_end(&mut response);
    let response = String::from_utf8_lossy(&response);
    assert!(!response.contains("delivered:"), "{response}");
    let outbound = workdir.census("outbound");
    let markers = outbound.iter().filter(|name| name.ends_with(".marker"));
    assert_eq!(markers.count(), 1, "{outbound:?}");

    // Free the provider so that a second dispatch after restart would be seen.
    provider.release.send(()).unwrap();
    let restarted = Server::spawn(&workdir, &args);
    let port = restarted.port;
    let (status, body) = http(port, "GET", "/v1/jobs/1", "", Some(&token));
    assert_eq!(status, 200, "{body}");
    assert_eq!(field(&body, "state"), "completed");
    assert_eq!(field(&body, "webhook"), "uncertain");
    let (status, body) = http(port, "POST", "/v1/jobs/1/complete", "", Some(&token));
    assert_eq!(status, 409, "{body}");
    assert_eq!(health(port).1, before + 1);
    assert_eq!(workdir.census("outbound"), outbound);
    assert_eq!(provider.finish(), 1, "no dispatch after restart");
}

#[test]
fn invalid_limits_are_refused_before_any_host_work() {
    let workdir = Workdir::create("concurrent-flags");
    // No configuration exists: a limit that slipped through would be reported
    // as an unreadable configuration instead of opening a listener.
    let refuse = |flag: &str, extra: &[&str]| {
        let mut command = Command::new(SERVER);
        command.arg("serve").args(["--port", "9"]);
        for (name, path) in [
            ("--project", workdir.example_project()),
            ("--config", workdir.path("service.config.json")),
            ("--state-dir", workdir.path("state")),
            ("--outbound-dir", workdir.path("outbound")),
            ("--secrets-dir", workdir.path("secrets")),
            ("--bundle-dir", workdir.path("bundle")),
        ] {
            command.arg(name).arg(path);
        }
        let output = command.args(extra).stdin(Stdio::null()).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{extra:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{extra:?}: {output:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(
            stderr.contains(flag) && !stderr.contains("unknown flag"),
            "{extra:?}: {stderr}"
        );
        assert!(
            !stderr.contains("cannot read service configuration"),
            "{extra:?}: {stderr}"
        );
    };
    for value in ["0", "17", "many"] {
        refuse("--workers", &["--workers", value]);
    }
    for (flag, above) in [
        ("--queue-capacity", "65"),
        ("--request-timeout-ms", "30001"),
        ("--drain-timeout-ms", "30001"),
    ] {
        refuse(flag, &[flag, "1"]);
        for value in ["0", above] {
            refuse(flag, &["--workers", "1", flag, value]);
        }
    }
    for directory in ["state", "outbound", "bundle"] {
        assert!(workdir.census(directory).is_empty(), "{directory} touched");
    }
}
