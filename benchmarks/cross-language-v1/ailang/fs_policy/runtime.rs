//! Run the same verified source bytes as the standalone declaration check.
//! Only use with generated fixtures under the harness's private scratch root.
use semaprax::filesystem_provider::{
    FileAccess, FileFailure, ReadOnlyFileProvider, ScopedFileProvider,
};
use semaprax::hosted_interpreter::execute_filesystem_command;
use semaprax::interpreter::CommandEvaluationOutcome;
use semaprax::{hir, parse, verify};
use std::io::{self, Read};

fn main() {
    let mut source = String::new();
    io::stdin().read_to_string(&mut source).unwrap();
    let ast = parse(&source, "probe.spx").unwrap();
    let diagnostics = verify::verify(&ast);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let module = hir::resolve(&ast).unwrap();
    let mut provider =
        ScopedFileProvider::open(std::env::current_dir().unwrap(), FileAccess::ReadWrite).unwrap();
    let run = |files: &mut dyn semaprax::filesystem_provider::FileProvider| {
        execute_filesystem_command(&module, "probe.run", files, 100_000)
            .unwrap()
            .outcome
    };
    let outcome = match std::env::args().nth(1).as_deref() {
        Some("read") => run(&mut ReadOnlyFileProvider::new(&mut provider)),
        Some("subtree") => run(&mut ReadOnlyFileProvider::subtree(&mut provider, b"in").unwrap()),
        Some("write") => run(&mut provider),
        _ => panic!("missing or unknown policy"),
    };
    match outcome {
        CommandEvaluationOutcome::ReturnedBool(true) => println!("ok"),
        CommandEvaluationOutcome::LanguageFailure(status) => {
            assert_eq!(status.domain_id(), "semaprax.filesystem.v1");
            assert_eq!(status.code(), FileFailure::AuthorityDenied.status_code());
            println!("{}:{}", status.domain_id(), status.code());
        }
        other => panic!("unexpected result {other:?}"),
    }
}
