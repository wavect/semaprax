//! Public hosted WSS authority checks, runnable without lib unit tests.
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use semaprax::hosted_interpreter::{execute_network_command, HostedCommandInput};
use semaprax::interpreter::CommandEvaluationOutcome;
use semaprax::network_provider::websocket::{WebSocketGrant, WebSocketLimits, WebSocketProvider};
use semaprax::network_provider::{
    Deadline, DeadlinePolicy, NetworkFailure, NetworkProvider, ProviderConnection, WaitState,
};

struct NoNetwork;
impl NetworkProvider for NoNetwork {
    fn start_invocation(&mut self) -> Option<Deadline> {
        Some(DeadlinePolicy::new(Duration::from_secs(1)).start())
    }
    fn connect(&mut self, _: &str, _: u16) -> Result<ProviderConnection, NetworkFailure> {
        panic!("denied request reached cleartext transport")
    }
    fn connect_tls(&mut self, _: &str, _: u16) -> Result<ProviderConnection, NetworkFailure> {
        panic!("denied request reached TLS transport")
    }
    fn send(&mut self, _: ProviderConnection, _: &[u8]) -> Result<usize, NetworkFailure> {
        panic!("denied request sent data")
    }
    fn recv(&mut self, _: ProviderConnection, _: usize) -> Result<Vec<u8>, NetworkFailure> {
        panic!("denied request received data")
    }
    fn wait(&mut self, _: ProviderConnection, _: u32) -> Result<WaitState, NetworkFailure> {
        panic!("denied request waited on a connection")
    }
    fn settle(&mut self) {}
    fn close(&mut self, _: ProviderConnection) -> Result<(), NetworkFailure> {
        panic!("denied request opened a connection")
    }
}

#[test]
fn denied_wss_and_cancelled_connection_do_not_reach_transport() {
    let source = include_str!("../../examples/websocket-client/client.spx");
    let ast = semaprax::parse(source, "websocket-client.spx").unwrap();
    assert!(semaprax::verify::verify(&ast).is_empty());
    let program = semaprax::hir::resolve(&ast).unwrap();
    for (grants, cancelled, expected) in [
        (vec![], false, 6),
        (
            vec![WebSocketGrant::new("wss://localhost/chat").unwrap()],
            true,
            1,
        ),
    ] {
        let mut provider = WebSocketProvider::new(
            NoNetwork,
            grants,
            WebSocketLimits::default(),
            Arc::new(AtomicBool::new(cancelled)),
        )
        .unwrap();
        let result = execute_network_command(
            &program,
            "websocket.client.run",
            &HostedCommandInput::default(),
            &mut provider,
            100_000,
        )
        .unwrap();
        let CommandEvaluationOutcome::LanguageFailure(status) = result.evaluation.outcome else {
            panic!("expected refusal")
        };
        assert_eq!(
            (status.domain_id(), status.code()),
            ("semaprax.network-service.v1", expected)
        );
        assert!(result.stdout.is_empty());
    }
}
