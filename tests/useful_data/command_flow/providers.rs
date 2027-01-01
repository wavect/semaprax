//! Standalone host-provider preflight regression for command flow policy.
use semaprax::filesystem_provider::{FileFailure, FileProvider};
use semaprax::hosted_interpreter::flow::{Denial, Policy};
use semaprax::hosted_interpreter::HostedCommandInput;
use semaprax::network_provider::{NetworkFailure, NetworkProvider, ProviderConnection, WaitState};

struct NoFiles;
impl FileProvider for NoFiles {
    fn read(&mut self, _: &[u8], _: usize) -> Result<Vec<u8>, FileFailure> {
        panic!("filesystem read reached provider")
    }
    fn write_new(&mut self, _: &[u8], _: &[u8]) -> Result<usize, FileFailure> {
        panic!("filesystem write reached provider")
    }
    fn settle(&mut self) {
        panic!("filesystem settlement reached provider")
    }
}

struct NoNetwork;
impl NetworkProvider for NoNetwork {
    fn connect(&mut self, _: &str, _: u16) -> Result<ProviderConnection, NetworkFailure> {
        panic!("network connect reached provider")
    }
    fn send(&mut self, _: ProviderConnection, _: &[u8]) -> Result<usize, NetworkFailure> {
        panic!("network send reached provider")
    }
    fn recv(&mut self, _: ProviderConnection, _: usize) -> Result<Vec<u8>, NetworkFailure> {
        panic!("network receive reached provider")
    }
    fn wait(&mut self, _: ProviderConnection, _: u32) -> Result<WaitState, NetworkFailure> {
        panic!("network wait reached provider")
    }
    fn close(&mut self, _: ProviderConnection) -> Result<(), NetworkFailure> {
        panic!("network close reached provider")
    }
    fn settle(&mut self) {
        panic!("network settlement reached provider")
    }
}

#[test]
fn denied_file_to_file_never_calls_provider() {
    let source = r#"
module flow.files;
permit { fs.read, fs.write }
@id("flow.copy") fn copy() -> bool uses { fs.read, fs.write } {
    let input = [105u8, 110u8];
    let bytes = file_read(array_as_slice(input), 2usize, 64usize);
    let view = bytes_as_slice(bytes);
    let output = [111u8, 117u8, 116u8];
    file_write_new(array_as_slice(output), 3usize, view, byte_len(view)) == byte_len(view)
}
@id("main") fn main() -> i64 { 0 }
"#;
    let ast = semaprax::check(source, "flow-files.spx").expect("checked file fixture");
    let policy = Policy::from_json(br#"{"protect":["fs.read"],"release":[]}"#).unwrap();
    assert!(matches!(
        policy.execute_filesystem(&ast, "flow.copy", &mut NoFiles, 100_000),
        Err(Denial::Denied)
    ));
}

#[test]
fn denied_argument_to_network_never_calls_provider() {
    let source = r#"
module flow.network;
permit { network.connect, network.read, network.write, process.args.read, process.stdout.write }
@id("flow.connect") fn connect() -> bool uses { network.connect, process.args.read } {
    let host = arg_utf8(0usize);
    let bytes = str_as_bytes(host);
    let handle = net_connect(bytes, 80usize);
    net_close(handle) == 0usize
}
@id("main") fn main() -> i64 { 0 }
"#;
    let ast = semaprax::check(source, "flow-network.spx").expect("checked network fixture");
    let policy = Policy::from_json(br#"{"protect":["process.args.read"],"release":[]}"#).unwrap();
    let input = HostedCommandInput {
        arguments: vec!["private.example".to_owned()],
        stdin: vec![],
    };
    assert!(matches!(
        policy.execute_network(&ast, "flow.connect", &input, &mut NoNetwork, 100_000),
        Err(Denial::Denied)
    ));
}
