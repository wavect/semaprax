//! One frame trace through the interpreter, the generated Web package and a
//! native Rust host (`docs/FRAME-INPUT-V1.md`), compared after every step.

use super::{absolute_missing, binary, effectful_tools_available, fixture_lock, stderr, TestRoot};
use semaprax::interpreter::{interpret, InterpreterOptions};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;

const TRACE: &str = include_str!("../../../../examples/frame-input/trace.txt");
const SOURCE: &str = include_str!("../../../../examples/frame-input/frame.spx");

/// `session state` per submitted frame, worked out by hand. State is twice the
/// position, plus one while the marker moves down.
const EXPECTED: &str = "\
0 0
1 0
0 33334
1 500000
0 100000
0 100000
1 1000000
0 refused
0 100000
0 100002
1 1480000
1 1980000
1 1770001
1 refused
1 refused
1 refused
1 refused
0 refused
0 refused
0 100202
1 1770001
1 refused
0 100202
0 refused
0 100202
2 refused
2 10
2 refused
";

fn example(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/frame-input")
        .join(relative)
}

fn interpreted(source: &Path, trace: &str) -> String {
    // Previous sequence, previous elapsed time, previous mode and state.
    let mut sessions = BTreeMap::<String, [String; 4]>::new();
    let mut output = String::new();
    for line in trace.lines() {
        let (restore, fields) = match line.strip_prefix("restore ") {
            Some(fields) => (true, fields),
            None => (false, line),
        };
        let fields = fields.split(' ').map(str::to_owned).collect::<Vec<_>>();
        let [id, first, second, third, fourth]: [String; 5] = fields.try_into().unwrap();
        if restore {
            sessions.insert(id, [first, second, third, fourth]);
            continue;
        }
        let session = sessions
            .entry(id.clone())
            .or_insert_with(|| ["-1", "0", "0", "0"].map(str::to_owned));
        let [sequence, elapsed, mode, world] = session.clone();
        let arguments = [
            sequence,
            elapsed,
            mode,
            first.clone(),
            second.clone(),
            third,
            fourth.clone(),
            world,
        ];
        let result = interpret(
            source,
            "frame.update",
            &arguments,
            &InterpreterOptions::default(),
        )
        .unwrap_or_else(|errors| panic!("{line}: {errors:?}"));
        let json: serde_json::Value = serde_json::from_str(&result.envelope).unwrap();
        let outcome = &json["payload"]["outcome"];
        if result.returned {
            let world = outcome["value"].as_str().unwrap().to_owned();
            output.push_str(&format!("{id} {world}\n"));
            *session = [first, second, fourth, world];
        } else {
            assert_eq!(
                outcome["status"]["domain_id"], "semaprax.contract.v1",
                "{line}: {outcome}"
            );
            output.push_str(&format!("{id} refused\n"));
        }
    }
    output
}

fn of_session(lines: &str, id: &str) -> String {
    lines
        .lines()
        .filter(|line| line.split(' ').next() == Some(id))
        .map(|line| format!("{line}\n"))
        .collect()
}

#[test]
fn frame_trace_matches_in_interpreter_and_web_package() {
    let root = TestRoot::new();
    let source = root.0.join("frame.spx");
    fs::write(&source, SOURCE).unwrap();
    assert_eq!(interpreted(&source, TRACE), EXPECTED);

    let package = root.0.join("generated");
    let program = semaprax::check(SOURCE, "frame.spx").unwrap();
    semaprax::wasm::build_web_with_scalar_exports(
        &program,
        &package,
        &["frame.position".to_owned(), "frame.update".to_owned()],
    )
    .unwrap();
    let replay = |trace: &str| {
        let path = root.0.join("trace.txt");
        fs::write(&path, trace).unwrap();
        let result = Command::new("node")
            .arg(example("replay.mjs"))
            .arg(&package)
            .arg(&path)
            .output()
            .expect("run node");
        assert!(result.status.success(), "{}", stderr(&result));
        String::from_utf8(result.stdout).unwrap()
    };
    assert_eq!(replay(TRACE), EXPECTED);
    // A session gives the same states without the frames of the other one.
    for id in ["0", "1"] {
        assert_eq!(replay(&of_session(TRACE, id)), of_session(EXPECTED, id));
    }
}

#[test]
fn configured_native_rust_host_replays_the_same_frame_trace() {
    if !effectful_tools_available() || std::env::var_os("CARGO").is_none() {
        eprintln!("skipped: needs CARGO, RUSTC, CLANG and SEMAPRAX_ARCHIVER");
        return;
    }
    let (root, sdk) = absolute_missing("generated-sdk");
    let built = binary()
        .args(["source", "--stdin", "--export", "frame.update", "--output"])
        .arg(&sdk)
        .stdin(File::open(example("frame.spx")).unwrap())
        .output()
        .unwrap();
    assert!(built.status.success(), "{}", stderr(&built));

    let host = root.0.join("rust-host");
    fs::create_dir_all(host.join("src")).unwrap();
    for file in ["Cargo.toml", "src/main.rs"] {
        fs::copy(example("rust-host").join(file), host.join(file)).unwrap();
    }
    let cargo = std::env::var_os("CARGO").unwrap();
    let lock = fixture_lock::resolve_offline(&cargo, &host);
    assert!(lock.status.success(), "{}", stderr(&lock));
    let run = Command::new(&cargo)
        .args(["run", "--locked", "--offline", "--quiet", "--manifest-path"])
        .arg(host.join("Cargo.toml"))
        .env("CARGO_TARGET_DIR", root.0.join("cargo-target"))
        .stdin(File::open(example("trace.txt")).unwrap())
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(String::from_utf8(run.stdout).unwrap(), EXPECTED);
}
