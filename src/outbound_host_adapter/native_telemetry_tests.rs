//! Service-configured loopback TLS evidence for every typed telemetry signal.
//!
//! This is deliberately a sibling of `native_tests`: the private test root is
//! repeated rather than making the existing HTTP corpus a mutable test support
//! API. The only authority in this file is an explicitly constructed trusted
//! host policy for one held loopback listener.

use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpListener};
use std::sync::Arc;
use std::thread::JoinHandle;

use super::native_tests::trusted_configs;
use super::*;

#[derive(Clone, Copy)]
struct SignalExpectation {
    route: &'static str,
    content_type: &'static str,
    identity_header: &'static str,
    body_marker: &'static str,
}

const METRIC: SignalExpectation = SignalExpectation {
    route: "/v1/metrics",
    content_type: "application/vnd.semaprax.metric.v1+json",
    identity_header: "x-semaprax-observation-id: service-metric-1",
    body_marker: "service.requests",
};
const SPAN: SignalExpectation = SignalExpectation {
    route: "/v1/spans",
    content_type: "application/vnd.semaprax.span.v1+json",
    identity_header: "x-semaprax-span-id: 0123456789abcdef",
    body_marker: "service.authorize",
};
const EVENT: SignalExpectation = SignalExpectation {
    route: "/v1/events",
    content_type: "application/json",
    identity_header: "x-semaprax-event-id: service-event-1",
    body_marker: "service.event",
};

/// Retain the certificate's localhost identity while pinning this test's only
/// resolution to the held loopback listener.
fn loopback_adapter(tls: rustls::ClientConfig, port: u16) -> NativeHttpsAdapter {
    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .tls_backend_preconfigured(tls)
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .pool_max_idle_per_host(3)
        .resolve("localhost", SocketAddr::from(([127, 0, 0, 1], port)))
        .build()
        .expect("explicit loopback transport config");
    NativeHttpsAdapter { client }
}

fn read_request(
    stream: &mut rustls::StreamOwned<rustls::ServerConnection, std::net::TcpStream>,
) -> (String, Vec<u8>) {
    let mut headers = Vec::new();
    let mut byte = [0u8; 1];
    while !headers.ends_with(b"\r\n\r\n") {
        stream
            .read_exact(&mut byte)
            .expect("bounded request headers");
        headers.push(byte[0]);
        assert!(headers.len() <= 16_384, "request headers are bounded");
    }
    let headers = String::from_utf8(headers).expect("request headers are ASCII");
    let length = headers
        .lines()
        .find_map(|line| line.strip_prefix("content-length: "))
        .expect("request has content length")
        .parse::<usize>()
        .expect("content length is decimal");
    let mut body = vec![0; length];
    stream.read_exact(&mut body).expect("request body");
    (headers, body)
}

fn serve_all(
    config: rustls::ServerConfig,
    expected: [SignalExpectation; 3],
) -> (u16, JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("loopback bind");
    let port = listener.local_addr().expect("listener address").port();
    let worker = std::thread::spawn(move || {
        let config = Arc::new(config);
        for signal in expected {
            let (socket, _) = listener.accept().expect("one TLS client per signal");
            socket
                .set_read_timeout(Some(std::time::Duration::from_millis(250)))
                .expect("read timeout");
            let connection = rustls::ServerConnection::new(config.clone()).expect("TLS server");
            let mut stream = rustls::StreamOwned::new(connection, socket);
            let (headers, body) = read_request(&mut stream);
            assert!(
                headers.starts_with(&format!("POST {} HTTP/1.1\r\n", signal.route)),
                "collector signal stays on its fixed route"
            );
            assert!(
                headers
                    .lines()
                    .any(|line| line == format!("content-type: {}", signal.content_type)),
                "typed content type reaches the TLS peer"
            );
            assert!(
                headers.lines().any(|line| line == signal.identity_header),
                "typed signal identity reaches the TLS peer"
            );
            assert!(
                String::from_utf8(body)
                    .expect("canonical JSON")
                    .contains(signal.body_marker),
                "typed canonical body reaches the TLS peer"
            );
            stream
                .write_all(
                    b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .expect("bounded response write");
            stream.flush().expect("response flush");
        }
    });
    (port, worker)
}

fn host_service_configuration(telemetry_origin: &str) -> Vec<u8> {
    let mut value = serde_json::json!({
        "schema": "semaprax.service-config.v1",
        "mode": "host",
        "database": {"adapter":"snapshot","dsn_secret_ref":null,"migration_table":"semaprax_migrations"},
        "http": {"adapter":"native","listen_origin":"https://service.example","tls_profile":"modern"},
        "secrets": {"password_pepper_ref":"auth.pepper","session_signing_key_ref":"auth.session","webhook_signing_key_ref":"webhook.signing"},
        "telemetry": {"adapter":"semaprax-json-events","endpoint_origin":telemetry_origin},
    });
    value.sort_all_objects();
    let mut bytes = serde_json::to_vec(&value).expect("canonical host configuration");
    bytes.push(b'\n');
    bytes
}

fn telemetry_target(configuration: &[u8]) -> TelemetryCollectorTarget {
    let request = crate::project::derive_service_host_adapter_request_v1(configuration)
        .expect("checked host configuration renders an independently valid request");
    TelemetryCollectorTarget::for_trusted_host(
        request
            .telemetry()
            .expect("host request retains telemetry intent")
            .endpoint_origin(),
    )
    .expect("checked host origin is a collector target")
}

fn capability(port: u16, invocation: &str) -> OutboundCapability {
    OutboundCapability::grant_for_trusted_host(
        "sha256:service-native-telemetry",
        invocation,
        OutboundPolicy::new(
            "service.native.telemetry.v1",
            [format!("https://localhost:{port}")],
            4_096,
            512,
            2_000,
            8,
            8,
        )
        .expect("bounded trusted host policy"),
    )
    .expect("trusted host grant")
}

fn metric() -> MetricExport {
    MetricExport {
        stable_metric_id: "service.requests".into(),
        observation_id: "service-metric-1".into(),
        labels: vec![("region".into(), "loopback".into())],
        kind: MetricKind::CounterIncrement(1),
    }
}

fn span() -> SpanExport {
    SpanExport {
        trace_id: "0123456789abcdef0123456789abcdef".into(),
        span_id: "0123456789abcdef".into(),
        parent_span_id: Some("fedcba9876543210".into()),
        name: "service.authorize".into(),
        duration_micros: 42,
        status: SpanStatus::Ok,
        attributes: vec![ExportField {
            name: "region".into(),
            value: ExportFieldValue::Public("loopback".into()),
        }],
    }
}

fn event() -> ExportEvent {
    ExportEvent {
        stable_event_id: "service-event-1".into(),
        labels: vec![("service".into(), "task".into())],
        fields: vec![ExportField {
            name: "kind".into(),
            value: ExportFieldValue::Public("service.event".into()),
        }],
    }
}

#[test]
fn checked_service_host_request_dispatches_all_typed_signals_over_private_tls() {
    let (client, server) = trusted_configs();
    let (port, worker) = serve_all(server, [METRIC, SPAN, EVENT]);
    let origin = format!("https://localhost:{port}");
    let configuration = host_service_configuration(&origin);

    let wrong_port = if port == u16::MAX { port - 1 } else { port + 1 };
    let wrong_policy = OutboundCapability::grant_for_trusted_host(
        "sha256:service-native-telemetry",
        "service-telemetry-wrong-policy",
        OutboundPolicy::new(
            "service.native.telemetry.wrong.v1",
            [format!("https://localhost:{wrong_port}")],
            4_096,
            512,
            2_000,
            8,
            8,
        )
        .expect("individually valid but mismatched policy"),
    )
    .expect("trusted host grant");
    assert!(
        matches!(
            TelemetryCollectorCapability::bind_for_trusted_host(
                wrong_policy,
                telemetry_target(&configuration),
            ),
            Err(CollectorRefusal::AuthorityDenied)
        ),
        "a mismatched host grant refuses before an adapter exists"
    );

    let mut drifted: serde_json::Value = serde_json::from_slice(&configuration).unwrap();
    drifted["telemetry"]["endpoint_origin"] = serde_json::json!("http://localhost:1");
    drifted.sort_all_objects();
    let mut drifted = serde_json::to_vec(&drifted).unwrap();
    drifted.push(b'\n');
    assert!(
        crate::project::derive_service_host_adapter_request_v1(&drifted).is_err(),
        "insecure configuration drift refuses before policy, capability, or adapter work"
    );

    let mut native = loopback_adapter(client, port);
    let mut metric_session = MetricExportSession::new(1).unwrap();
    let metric_receipt = metric_session
        .reconcile(
            TelemetryCollectorCapability::bind_for_trusted_host(
                capability(port, "service-telemetry-metric"),
                telemetry_target(&configuration),
            )
            .unwrap()
            .prepare_metric(2_000, metric())
            .unwrap(),
            &mut native,
        )
        .unwrap();
    assert!(!metric_receipt.was_replayed());

    let mut span_session = SpanExportSession::new(1).unwrap();
    let span_receipt = span_session
        .reconcile(
            TelemetryCollectorCapability::bind_for_trusted_host(
                capability(port, "service-telemetry-span"),
                telemetry_target(&configuration),
            )
            .unwrap()
            .prepare_span(2_000, span())
            .unwrap(),
            &mut native,
        )
        .unwrap();
    assert!(!span_receipt.was_replayed());

    let mut event_session = ExportEventSession::new(1).unwrap();
    let event_receipt = event_session
        .reconcile(
            TelemetryCollectorCapability::bind_for_trusted_host(
                capability(port, "service-telemetry-event"),
                telemetry_target(&configuration),
            )
            .unwrap()
            .prepare_event(2_000, event())
            .unwrap(),
            &mut native,
        )
        .unwrap();
    assert!(!event_receipt.was_replayed());
    worker.join().expect("all three typed TLS requests");

    // The listener is now gone. A regression that re-enters the physical
    // adapter would make this exact replay fail instead of returning a receipt.
    assert!(metric_session
        .reconcile(
            TelemetryCollectorCapability::bind_for_trusted_host(
                capability(port, "service-telemetry-metric"),
                telemetry_target(&configuration),
            )
            .unwrap()
            .prepare_metric(2_000, metric())
            .unwrap(),
            &mut native,
        )
        .unwrap()
        .was_replayed());
    assert!(span_session
        .reconcile(
            TelemetryCollectorCapability::bind_for_trusted_host(
                capability(port, "service-telemetry-span"),
                telemetry_target(&configuration),
            )
            .unwrap()
            .prepare_span(2_000, span())
            .unwrap(),
            &mut native,
        )
        .unwrap()
        .was_replayed());
    assert!(event_session
        .reconcile(
            TelemetryCollectorCapability::bind_for_trusted_host(
                capability(port, "service-telemetry-event"),
                telemetry_target(&configuration),
            )
            .unwrap()
            .prepare_event(2_000, event())
            .unwrap(),
            &mut native,
        )
        .unwrap()
        .was_replayed());
}
