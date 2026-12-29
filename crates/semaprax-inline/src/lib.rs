//! Cargo build dependency for one inline native SEMAPRAX module.
//! The application is parsed as data. Only the configured SDK builder and
//! toolchain run before Cargo compiles the consumer.
#![forbid(unsafe_code)]

mod declaration;
mod diagnostic;
mod input;

use declaration::Declaration;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, fs};

const MAX_HOST: u64 = 17 * 1024 * 1024;
const SDK: &str = "semaprax_inline_sdk";

fn text(path: &Path) -> &str {
    path.to_str()
        .filter(|s| !s.contains(['\n', '\r']))
        .expect("SPX-INLINE001 expected a single-line UTF-8 path")
}

fn configured(name: &str) -> PathBuf {
    let path = PathBuf::from(env::var_os(name).unwrap_or_default());
    assert!(
        path.is_absolute(),
        "SPX-INLINE001 set {name} to an absolute path"
    );
    text(&path);
    path
}

fn tool(name: &str) -> PathBuf {
    println!("cargo:rerun-if-env-changed={name}");
    let path = configured(name);
    assert!(path.is_file(), "SPX-INLINE001 missing tool {name}");
    let resolved = path
        .canonicalize()
        .expect("SPX-INLINE001 cannot resolve tool");
    println!("cargo:rerun-if-changed={}", text(&path));
    if path != resolved {
        println!("cargo:rerun-if-changed={}", text(&resolved));
    }
    path
}

fn generate(decl: &Declaration, out: &Path, target: &str, file: &str) {
    let mut cmd = Command::new(tool("SEMAPRAX_INLINE_BUILDER"));
    cmd.env_clear().current_dir(out).env("TMPDIR", out);
    for name in ["CLANG", "RUSTC", "SEMAPRAX_ARCHIVER"] {
        cmd.env(name, tool(name));
    }
    #[cfg(windows)]
    for name in ["SystemRoot", "SEMAPRAX_VCTOOLS"] {
        println!("cargo:rerun-if-env-changed={name}");
        cmd.env(name, configured(name));
    }
    cmd.args(["source", "--stdin", "--diagnostic-json"]);
    for (flag, ids) in [
        ("--export", &decl.exports),
        ("--import", &decl.imports),
        ("--capability", &decl.capabilities),
    ] {
        for id in ids {
            cmd.arg(flag).arg(id);
        }
    }

    // OUT_DIR belongs to this Cargo build. Only replace our private SDK
    // directory, and never follow a redirected output on a repeated build.
    let sdk = out.join(SDK);
    if let Ok(metadata) = sdk.symlink_metadata() {
        assert!(
            metadata.file_type().is_dir(),
            "SPX-INLINE001 invalid SDK output"
        );
        fs::remove_dir_all(&sdk).expect("SPX-INLINE001 cannot clear previous SDK");
    }
    let mut child = cmd
        .arg("--output")
        .arg(&sdk)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("SPX-INLINE001 cannot start native SDK builder");
    let sent = child
        .stdin
        .take()
        .unwrap()
        .write_all(decl.source.as_bytes());
    let output = child
        .wait_with_output()
        .expect("SPX-INLINE003 SDK builder interrupted");
    if sent.is_err() || !output.status.success() {
        let reason = diagnostic::describe(&output.stderr, file, decl.raw_start, &decl.source)
            .unwrap_or_else(|| {
                "native SDK build refused. Check the builder version and configured tools".into()
            });
        panic!("SPX-INLINE003 {reason}");
    }
    // Never relay a tool's stdout as Cargo instructions.
    let result: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("SPX-INLINE003 malformed SDK result");
    assert!(
        result["schema"] == "semaprax.native-rust-sdk-result.v1"
            && result["target_triple"] == target
            && result["crate_name"] == "semaprax-generated-native-rust-sdk",
        "SPX-INLINE003 unexpected SDK result or target"
    );
}

/// Call once from `build.rs` with the package-relative Rust source path.
/// A missing tool, invalid selection or rejected program stops Cargo.
pub fn build(source: &str) {
    compile(source, false);
}

/// Call from a dedicated local dependency directly below the application
/// package. The source path is relative to that parent package. Include
/// `semaprax_inline.rs` at the dependency's crate root and import its
/// `semaprax!` macro in the application. Only the dependency compiles FFI.
pub fn build_adapter(source: &str) {
    compile(source, true);
}

fn compile(source: &str, adapter: bool) {
    let relative = Path::new(source);
    let manifest = configured("CARGO_MANIFEST_DIR");
    let (input, path) = input::resolve(&manifest, source, adapter);
    if adapter {
        let parent = manifest.parent().unwrap().join("Cargo.toml");
        println!("cargo:rerun-if-changed={}", text(&parent));
    }
    println!("cargo:rerun-if-changed={}", text(&input));
    if path != input {
        println!("cargo:rerun-if-changed={}", text(&path));
    }
    let target = env::var("TARGET").unwrap();
    assert_eq!(
        env::var("HOST").unwrap(),
        target,
        "SPX-INLINE001 cross compilation is unsupported"
    );
    let mut rust = String::new();
    fs::File::open(path)
        .unwrap()
        .take(MAX_HOST + 1)
        .read_to_string(&mut rust)
        .expect("SPX-INLINE002 cannot read UTF-8 Rust input");
    assert!(
        rust.len() as u64 <= MAX_HOST,
        "SPX-INLINE002 Rust input exceeds 17 MiB"
    );
    let decl = declaration::parse(&rust).unwrap_or_else(|e| panic!("SPX-INLINE002 {e}"));
    let out = configured("OUT_DIR");
    generate(&decl, &out, &target, text(relative));

    // Keep the matcher identical across both routes. In the adapter the
    // SDK is included once, in the dependency. $crate resolves there even
    // when the consumer renames the dependency in its Cargo manifest.
    let sdk = format!(r#"include!(concat!(env!("OUT_DIR"), "/{SDK}/src/lib.rs"));"#);
    let name = &decl.name;
    let (before, expansion) = if adapter {
        (
            format!("#[doc(hidden)] pub mod __semaprax_sdk {{ {sdk} }}\n#[macro_export]"),
            format!("use $crate::__semaprax_sdk as {name};"),
        )
    } else {
        (
            String::new(),
            format!("#[allow(dead_code, unused_imports)] mod {name} {{ {sdk} }}"),
        )
    };
    let wrapper = format!(
        r#"{before}
macro_rules! semaprax {{
    ({pattern}) => {{ {expansion} }};
    ($($other:tt)*) => {{ compile_error!("SPX-INLINE004 declaration changed after SDK generation"); }};
}}
"#,
        pattern = decl.pattern,
    );
    fs::write(out.join("semaprax_inline.rs"), wrapper)
        .expect("SPX-INLINE003 cannot write bindings");
    println!(
        "cargo:rustc-link-search=native={}",
        text(&out.join(SDK).join("native"))
    );
    println!("cargo:rustc-link-lib=static=semaprax_native_rust_sdk");
}
