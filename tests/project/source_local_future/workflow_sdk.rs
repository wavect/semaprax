//! Execute the exact emitted bytes against the rlib from the same Cargo build.
use super::*;

#[test]
#[ignore = "requires an explicit rustc and matching checkout-private SEMAPRAX_WORKFLOW_RLIB"]
fn generated_workflow_consumer_and_local_only_rejection() {
    let compiler = PathBuf::from(std::env::var_os("RUSTC").unwrap());
    assert!(compiler.is_absolute());
    let library = PathBuf::from(std::env::var_os("SEMAPRAX_WORKFLOW_RLIB").unwrap())
        .canonicalize()
        .unwrap();
    let deps = library.parent().unwrap();
    assert_eq!(
        deps,
        std::env::current_exe()
            .unwrap()
            .canonicalize()
            .unwrap()
            .parent()
            .unwrap()
    );
    let fixture = Fixture::new();
    let rendered = with_authenticated_project(&fixture.manifest(), |snapshot| {
        snapshot.render_source_local_future_rust_module()
    })
    .unwrap();
    let root = fixture.0.join("workflow");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("sdk.rs"), rendered).unwrap();
    let compile = |name: &str, body: &str| {
        let path = root.join(format!("{name}.rs"));
        std::fs::write(&path, body).unwrap();
        Command::new(&compiler)
            .current_dir(&root)
            .args(["--edition=2021", "--extern"])
            .arg(format!("semaprax={}", library.display()))
            .arg("-L")
            .arg(format!("dependency={}", deps.display()))
            .arg(path)
            .arg("-o")
            .arg(root.join(name))
            .output()
            .unwrap()
    };
    let built = compile("consumer", include_str!("workflow_consumer.rs.in"));
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    for stale in [false, true] {
        let mut consumer = Command::new(root.join("consumer"));
        consumer.arg(fixture.manifest());
        if stale {
            fixture.write_source("app.spx", &APP.replace("seed + 1", "seed + 2"));
            consumer.arg("expect-stale");
        }
        let output = consumer.output().unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();
        println!("{stdout}");
        assert!(
            output.status.success(),
            "{stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(stdout.contains(if stale {
            "workflow-stale-refused"
        } else {
            "workflow-consumer-ok"
        }));
    }
    let refused = compile(
        "local",
        r#"
mod sdk { include!("sdk.rs"); }
fn send<T: Send>(_: T) {}
fn check(revision: std::sync::Arc<semaprax::project::ProjectRevision>) {
    let local = std::rc::Rc::new(1i64);
    send(sdk::run_workflow(revision, sdk::Grant::new(1).unwrap(), 1, 0, 2, 1000,
        move |request| std::future::ready(Ok::<_, ()>(request + *local)),
        std::future::pending()).unwrap());
}
fn main() {}
"#,
    );
    let error = String::from_utf8_lossy(&refused.stderr);
    assert!(
        !refused.status.success()
            && error.contains("E0277")
            && error.contains("Rc<i64>")
            && error.contains("Send"),
        "{error}"
    );
}
