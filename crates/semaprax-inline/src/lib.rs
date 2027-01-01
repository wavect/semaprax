//! Cargo build dependency for one inline native SEMAPRAX module.
//! The application is parsed as data. Only the configured SDK builder and
//! toolchain run before Cargo compiles the consumer.
#![forbid(unsafe_code)]

mod declaration;
mod diagnostic;
mod exchange;
mod input;

use declaration::Declaration;
use exchange::Report;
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

fn read_declaration(input: impl Read, module: Option<&Path>) -> Result<Declaration, String> {
    let mut rust = String::new();
    input
        .take(MAX_HOST + 1)
        .read_to_string(&mut rust)
        .map_err(|_| "cannot read UTF-8 Rust input")?;
    if rust.len() as u64 > MAX_HOST {
        return Err("Rust input exceeds 17 MiB".into());
    }
    match module {
        None => declaration::parse(&rust),
        Some(path) => declaration::parse_with_module(&rust, Some(&input::module_source(path)?)),
    }
}

fn selections(cmd: &mut Command, decl: &Declaration) {
    for (flag, ids) in [
        ("--export", &decl.exports),
        ("--import", &decl.imports),
        ("--capability", &decl.capabilities),
    ] {
        for id in ids {
            cmd.arg(flag).arg(id);
        }
    }
}

/// A preview refusal. Human diagnostics and editor reports use the same
/// checked SDK record. Never recover positions or codes from rendered text.
pub struct PreviewError(PreviewFailure);

enum PreviewFailure {
    Input(String),
    Tool(&'static str),
    Interrupted,
    Refused(Option<diagnostic::Detail>),
    Write,
}

impl PreviewError {
    fn code(&self) -> &'static str {
        match self.0 {
            PreviewFailure::Input(_) => "SPX-INLINE002",
            PreviewFailure::Tool(_) => "SPX-INLINE001",
            _ => "SPX-INLINE003",
        }
    }

    /// The one-line, source-free semaprax.inline-diagnostic.v1 record.
    pub fn diagnostic_json(&self) -> String {
        let detail = match &self.0 {
            PreviewFailure::Refused(d) => d.as_ref(),
            _ => None,
        };
        let position = |(line, column)| serde_json::json!({"column": column, "line": line});
        serde_json::json!({
            "code": self.code(),
            "rust": detail.and_then(|d| d.rust).map(position),
            "schema": "semaprax.inline-diagnostic.v1",
            "sdk_code": detail.map(|d| &d.code),
            "semaprax": detail.and_then(|d| d.semaprax).map(position),
        })
        .to_string()
    }
}

impl std::fmt::Display for PreviewError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "{} ", self.code())?;
        match &self.0 {
            PreviewFailure::Input(reason) => out.write_str(reason),
            PreviewFailure::Tool(reason) => out.write_str(reason),
            PreviewFailure::Interrupted => out.write_str("SDK preview interrupted"),
            PreviewFailure::Refused(Some(detail)) => out.write_str(&detail.describe("<stdin>")),
            PreviewFailure::Refused(None) => out.write_str("native SDK preview refused"),
            PreviewFailure::Write => out.write_str("cannot write SDK preview"),
        }
    }
}

impl std::fmt::Debug for PreviewError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self, out)
    }
}

impl std::error::Error for PreviewError {}

/// Read one Rust host and return the configured SDK builder's Rust API preview.
/// Only the decoded SEMAPRAX source and selections reach the trusted builder
/// named by `SEMAPRAX_INLINE_BUILDER`. No Cargo or native tools are needed.
pub fn preview_rust_api(input: impl Read) -> Result<Vec<u8>, String> {
    preview(input, Report::Capture, None, None)
        .map(|(_, report)| report)
        .map_err(|error| PreviewError(error).to_string())
}

/// As with [preview_rust_api], buffer the entire successful response before
/// publishing any bytes. Report a write error separately from SDK refusal.
pub fn write_rust_api(input: impl Read, output: impl Write) -> Result<(), PreviewError> {
    render_rust_api(input, output, None)
}

/// Like [write_rust_api], with an explicit SEMAPRAX file for `source file;`.
pub fn write_rust_api_with_module(
    input: impl Read,
    output: impl Write,
    path: &Path,
) -> Result<(), PreviewError> {
    render_rust_api(input, output, Some(path))
}

fn render_rust_api(
    input: impl Read,
    mut output: impl Write,
    module: Option<&Path>,
) -> Result<(), PreviewError> {
    let (_, report) = preview(input, Report::Capture, module, None).map_err(PreviewError)?;
    output
        .write_all(&report)
        .map_err(|_| PreviewError(PreviewFailure::Write))
}

/// Write the exact SEMAPRAX source passed to the SDK after it accepts the
/// selected declarations. This includes private helpers and authored text.
/// Do not append a newline or copy the configured tool's report to stdout.
pub fn write_source(input: impl Read, output: impl Write) -> Result<(), PreviewError> {
    render_source(input, output, None, None)
}

/// Like [write_source], with an explicit SEMAPRAX file for `source file;`.
pub fn write_source_with_module(
    input: impl Read,
    output: impl Write,
    path: &Path,
) -> Result<(), PreviewError> {
    render_source(input, output, Some(path), None)
}

/// Preview a shared module only when its declaration selects exactly one
/// expected export and grants no imports or capabilities.
pub fn write_source_with_expected_export(
    input: impl Read,
    output: impl Write,
    path: &Path,
    expected: &str,
) -> Result<(), PreviewError> {
    render_source(input, output, Some(path), Some(expected))
}

fn render_source(
    input: impl Read,
    mut output: impl Write,
    module: Option<&Path>,
    expected: Option<&str>,
) -> Result<(), PreviewError> {
    let (decl, _) = preview(input, Report::Discard, module, expected).map_err(PreviewError)?;
    output
        .write_all(decl.source.as_bytes())
        .map_err(|_| PreviewError(PreviewFailure::Write))
}

/// Write one bindings record after SDK acceptance. v2 marks closures with a null path.
/// v3 adds the shared host type. Only this report includes declared Rust paths.
/// Rust resolves and checks types when building the host, never during preview.
pub fn write_bindings(input: impl Read, output: impl Write) -> Result<(), PreviewError> {
    render_bindings(input, output, None)
}

/// Like [write_bindings], with an explicit SEMAPRAX file for `source file;`.
pub fn write_bindings_with_module(
    input: impl Read,
    output: impl Write,
    path: &Path,
) -> Result<(), PreviewError> {
    render_bindings(input, output, Some(path))
}

fn render_bindings(
    input: impl Read,
    mut output: impl Write,
    module: Option<&Path>,
) -> Result<(), PreviewError> {
    let (decl, _) = preview(input, Report::Discard, module, None).map_err(PreviewError)?;
    let bindings: Vec<_> = decl
        .bindings
        .iter()
        .map(|binding| {
            serde_json::json!({
                "name": binding.name,
                "path": binding.path(),
                "parameters": binding.parameters,
                "result": binding.result,
                "fallible": binding.fallible,
            })
        })
        .collect();
    let schema = if decl.host_type.is_some() {
        "semaprax.inline-bindings.v3"
    } else if decl.bindings.iter().any(|b| b.path().is_none()) {
        "semaprax.inline-bindings.v2"
    } else {
        "semaprax.inline-bindings.v1"
    };
    let mut record = serde_json::json!({
        "schema": schema,
        "module": decl.name,
        "capabilities": decl.capabilities,
        "bindings": bindings,
    });
    if let Some(host_type) = decl.host_type {
        record["state"] = host_type.into();
    }
    let mut report = record.to_string();
    report.push('\n');
    output
        .write_all(report.as_bytes())
        .map_err(|_| PreviewError(PreviewFailure::Write))
}

fn preview(
    input: impl Read,
    report: Report,
    module: Option<&Path>,
    expected: Option<&str>,
) -> Result<(Declaration, Vec<u8>), PreviewFailure> {
    let decl = read_declaration(input, module).map_err(PreviewFailure::Input)?;
    if let Some(expected) = expected {
        if decl.exports.len() != 1
            || decl.exports[0] != expected
            || !decl.imports.is_empty()
            || !decl.capabilities.is_empty()
        {
            return Err(PreviewFailure::Input(
                "expected exactly the requested export and no imports or capabilities".into(),
            ));
        }
    }
    let builder = env::var("SEMAPRAX_INLINE_BUILDER")
        .ok()
        .filter(|s| !s.contains(['\n', '\r']))
        .map(PathBuf::from)
        .filter(|path| path.is_absolute() && path.is_file())
        .ok_or(PreviewFailure::Tool(
            "set SEMAPRAX_INLINE_BUILDER to an absolute file path",
        ))?;
    let mut cmd = Command::new(builder);
    cmd.env_clear();
    if let Some(data) = &decl.owned {
        let mode = if data.utf8 {
            "preview-owned-utf8"
        } else {
            "preview-owned"
        };
        cmd.args([mode, "--stdin", "--diagnostic-json"]);
    } else {
        cmd.args(["preview", "--stdin", "--rust-api", "--diagnostic-json"]);
    }
    selections(&mut cmd, &decl);
    let child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| PreviewFailure::Tool("cannot start native SDK builder"))?;
    let (sent, output) = exchange::exchange(child, decl.source.as_bytes(), report)
        .map_err(|_| PreviewFailure::Interrupted)?;
    if !sent || !output.status.success() {
        return Err(PreviewFailure::Refused(diagnostic::parse(
            &output.stderr,
            decl.raw_start,
            &decl.source,
            decl.host_tokens.as_ref(),
        )));
    }
    if let Some(path) = module {
        if input::module_source(path).map_err(PreviewFailure::Input)? != decl.source {
            return Err(PreviewFailure::Input(
                "module changed during preview".into(),
            ));
        }
    }
    Ok((decl, output.stdout))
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
    let (mode, schema, package) = if let Some(data) = &decl.owned {
        let (mode, schema) = if data.utf8 {
            (
                "owned-utf8",
                "semaprax.standalone-owned-utf8-rust-sdk-result.v1",
            )
        } else {
            ("owned", "semaprax.standalone-owned-rust-sdk-result.v1")
        };
        (
            mode,
            schema,
            "semaprax-generated-native-rust-owned-data-sdk",
        )
    } else {
        (
            "source",
            "semaprax.native-rust-sdk-result.v1",
            "semaprax-generated-native-rust-sdk",
        )
    };
    #[cfg(windows)]
    if decl.owned.is_some() {
        for name in ["INCLUDE", "LIB"] {
            println!("cargo:rerun-if-env-changed={name}");
            let value = env::var_os(name).unwrap_or_else(|| panic!("SPX-INLINE001 set {name}"));
            cmd.env(name, value);
        }
    }
    cmd.args([mode, "--stdin", "--diagnostic-json"]);
    selections(&mut cmd, decl);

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
    let child = cmd
        .arg("--output")
        .arg(&sdk)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("SPX-INLINE001 cannot start native SDK builder");
    let (sent, output) = exchange::exchange(child, decl.source.as_bytes(), Report::Capture)
        .expect("SPX-INLINE003 SDK builder interrupted");
    if !sent || !output.status.success() {
        let reason = diagnostic::describe(
            &output.stderr,
            file,
            decl.raw_start,
            &decl.source,
            decl.host_tokens.as_ref(),
        )
        .unwrap_or_else(|| {
            "native SDK build refused. Check the builder version and configured tools".into()
        });
        panic!("SPX-INLINE003 {reason}");
    }
    // Never relay a tool's stdout as Cargo instructions.
    let result: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("SPX-INLINE003 malformed SDK result");
    assert!(
        result["schema"] == schema
            && result["target_triple"] == target
            && result["crate_name"] == package,
        "SPX-INLINE003 unexpected SDK result or target"
    );
}

/// Call once from `build.rs` with the package-relative Rust source path.
/// A missing tool, invalid selection or rejected program stops Cargo.
pub fn build(source: &str) {
    compile(source, false, None);
}

/// Call from a dedicated local dependency directly below the application
/// package. The source path is relative to that parent package. Include
/// `semaprax_inline.rs` at the dependency's crate root and import its
/// `semaprax!` macro in the application. Only the dependency compiles FFI.
pub fn build_adapter(source: &str) {
    compile(source, true, None);
}

/// Build a `source file;` host. Both paths are relative to the application package.
pub fn build_with_module(source: &str, module: &str) {
    compile(source, false, Some(module));
}

/// Like [build_adapter], with an explicit application-relative SEMAPRAX module.
pub fn build_adapter_with_module(source: &str, module: &str) {
    compile(source, true, Some(module));
}

// Keep each pointer type beside its named field. Descriptor order need
// not match source order. The caller's rustc resolves crate:: paths while
// $crate in an exported matcher still names the trusted bridge dependency.
fn connector(decl: &Declaration, adapter: bool, checks: &mut String) -> String {
    use std::fmt::Write as _;
    fn ty(name: &str) -> &'static str {
        match name {
            "unit" => "()",
            "i64" => "::core::primitive::i64",
            "bool" => "::core::primitive::bool",
            _ => unreachable!("checked import signature"),
        }
    }
    let mut fields = String::new();
    let receiver = decl
        .host_type
        .as_ref()
        .map(|name| format!("&mut {name},"))
        .unwrap_or_default();
    for (i, binding) in decl.bindings.iter().enumerate() {
        let parameters = binding
            .parameters
            .iter()
            .map(|name| ty(name))
            .collect::<Vec<_>>()
            .join(",");
        let result = ty(&binding.result);
        let output = if binding.fallible {
            format!("::core::result::Result<{result}, ImportError>")
        } else {
            result.into()
        };
        // Preserve the caller's tokens, spans and unsafe-code lint. Compare
        // them literally first, including the braces and all nested groups.
        let (check, body) = match &binding.target {
            declaration::Target::Path(path) => (String::new(), path.clone()),
            declaration::Target::Closure(group) => {
                let root = if adapter { "$crate::" } else { "" };
                writeln!(checks, "(@check{i} {group}) => {{}};").unwrap();
                (
                    format!("{root}semaprax!(@check{i} $callback{i});"),
                    format!("$callback{i}"),
                )
            }
        };
        writeln!(
            fields,
            "{}: {{ {check} let target: fn({receiver}{parameters}) -> {output} = {body}; target }},",
            binding.name
        )
        .unwrap();
    }
    // The Rust receiver never enters the SEMAPRAX signature. The safe
    // SDK reborrows it for each callback. Capture only that lifetime,
    // leaving temporary capability slices usable on Rust 2024 too.
    if let Some(host) = &decl.host_type {
        return format!(
            "pub fn connect<'host>(state: &'host mut {host}, capabilities: &[&::core::primitive::str])
                -> ::core::result::Result<NativeRustSdk<impl NativeRustSdkImports + use<'host>>, NativeRustSdkAdmissionError>
            {{
                NativeRustSdk::new(Functions {{ {fields} }}.with_state(state), capabilities)
            }}"
        );
    }
    format!(
        "pub fn connect(capabilities: &[&::core::primitive::str])
            -> ::core::result::Result<NativeRustSdk<impl NativeRustSdkImports + use<>>, NativeRustSdkAdmissionError>
        {{
            NativeRustSdk::new(Functions {{ {fields} }}, capabilities)
        }}"
    )
}

// Only emit Rust identifiers admitted by the closed declaration grammar.
// Each wrapper goes through the generated safe method, including its
// argument budget, context lifetime, settlement and result validation.
fn owned_exports(module: &str, functions: &[declaration::OwnedFn], root: &str) -> String {
    use std::fmt::Write as _;
    fn ty(spelling: &str) -> &'static str {
        match spelling {
            "&[u8]" => "&[::core::primitive::u8]",
            "&str" => "&::core::primitive::str",
            "i64" => "::core::primitive::i64",
            "u64" => "::core::primitive::u64",
            "bool" => "::core::primitive::bool",
            "String" => "::std::string::String",
            "Vec<u8>" => "::std::vec::Vec<::core::primitive::u8>",
            "Option<Vec<u8>>" => "::core::option::Option<::std::vec::Vec<::core::primitive::u8>>",
            "Result<Vec<u8>, i64>" => "::core::result::Result<::std::vec::Vec<::core::primitive::u8>, ::core::primitive::i64>",
            _ => unreachable!("checked owned-data type"),
        }
    }
    // Keep storage with its Rust owner. The SDK's invocation guard still
    // closes the context before any result is visible, including errors.
    let mut out = format!(
        "pub use {root}::CallError;
         pub struct Session({root}::NativeRustOwnedDataSdk);
         impl Session {{
             pub fn new() -> ::core::result::Result<Self, CallError> {{
                 {root}::NativeRustOwnedDataSdk::new().map(Self)
             }}"
    );
    let mut functions_out = String::new();
    // On these restricted names, only underscore and the separator need
    // escaping in the v8 stable-ID encoding.
    let prefix = module.replace('_', "_underscore_");
    for function in functions {
        let name = &function.name;
        let suffix = name.replace('_', "_underscore_");
        let mut signature = String::new();
        let mut arguments = String::new();
        for (i, parameter) in function.params.iter().enumerate() {
            write!(signature, "arg_{i}: {},", ty(parameter)).unwrap();
            write!(arguments, "arg_{i},").unwrap();
        }
        let result = ty(function.result);
        writeln!(
            out,
            "pub fn {name}(&mut self, {signature}) -> ::core::result::Result<{result}, CallError> {{
                self.0.spx_{prefix}_dot_{suffix}({arguments})
            }}"
        )
        .unwrap();
        writeln!(
            functions_out,
            "pub fn {name}({signature}) -> ::core::result::Result<{result}, CallError> {{
                Session::new()?.{name}({arguments})
            }}"
        )
        .unwrap();
    }
    out.push_str("}\n");
    out.push_str(&functions_out);
    out
}

fn compile(source: &str, adapter: bool, module: Option<&str>) {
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
    let module = module.map(|file| {
        let path = input::module_path(&manifest, file, adapter);
        println!("cargo:rerun-if-changed={}", text(&path));
        path
    });
    let decl = read_declaration(fs::File::open(path).unwrap(), module.as_deref())
        .unwrap_or_else(|e| panic!("SPX-INLINE002 {e}"));
    let out = configured("OUT_DIR");
    generate(
        &decl,
        &out,
        &target,
        text(module.as_deref().unwrap_or(relative)),
    );
    let guard = if let Some(path) = module {
        assert!(
            input::module_source(&path).is_ok_and(|bytes| bytes == decl.source),
            "SPX-INLINE004 module changed during SDK generation"
        );
        // A stale matcher can still see the same Rust token sequence. Check
        // the actual file again in the consuming crate, including for a bridge.
        let bytes = proc_macro2::Literal::byte_string(decl.source.as_bytes());
        let file = proc_macro2::Literal::string(text(&path));
        format!(
            r#"const _: () = {{
            const EXPECTED: &[::core::primitive::u8] = {bytes};
            const ACTUAL: &[::core::primitive::u8] = ::core::include_bytes!({file});
            match ACTUAL {{
                EXPECTED => (),
                _ => ::core::panic!("SPX-INLINE004 module changed after SDK generation"),
            }}
        }};"#
        )
    } else {
        String::new()
    };

    // Keep the matcher identical across both routes. In the adapter the
    // SDK is included once, in the dependency. $crate resolves there even
    // when the consumer renames the dependency in its Cargo manifest.
    let library = if decl.owned.is_some() {
        "lib.rs"
    } else {
        "src/lib.rs"
    };
    let sdk = format!(r#"include!(concat!(env!("OUT_DIR"), "/{SDK}/{library}"));"#);
    let name = &decl.name;
    let visibility = decl.visibility;
    let before = if adapter {
        format!("#[doc(hidden)] pub mod __semaprax_sdk {{ {sdk} }}\n#[macro_export]")
    } else {
        String::new()
    };
    // Effectful blocks use the full SDK so callers must supply the host
    // implementation and runtime grants before any callback can run.
    let mut checks = String::new();
    let expansion = if decl.shorthand && decl.imports.is_empty() && decl.capabilities.is_empty() {
        let (inner, root) = if adapter {
            (String::new(), "$crate::__semaprax_sdk")
        } else {
            (
                format!("mod __semaprax_sdk {{ {sdk} }}"),
                "self::__semaprax_sdk",
            )
        };
        let items = if let Some(data) = &decl.owned {
            owned_exports(name, &data.functions, root)
        } else {
            format!("pub use {root}::exports::*;
                pub use {root}::{{NativeRustSdkCallError as CallError, NativeRustSdkStatusClass as StatusClass}};")
        };
        format!("#[allow(dead_code, unused_imports)] {visibility}mod {name} {{ {inner} {items} }}")
    } else if !decl.bindings.is_empty() {
        let items = if adapter {
            "pub use $crate::__semaprax_sdk::*;"
        } else {
            sdk.as_str()
        };
        let connect = connector(&decl, adapter, &mut checks);
        format!(
            "#[allow(dead_code, unused_imports)] {visibility}mod {name} {{ {items} {connect} }}"
        )
    } else if adapter {
        format!("{visibility}use $crate::__semaprax_sdk as {name};")
    } else {
        format!("#[allow(dead_code, unused_imports)] {visibility}mod {name} {{ {sdk} }}")
    };
    let wrapper = format!(
        r#"{before}
macro_rules! semaprax {{
    {checks}({pattern}) => {{ {guard} {expansion} }};
    ($($other:tt)*) => {{ compile_error!("SPX-INLINE004 declaration changed after SDK generation"); }};
}}
"#,
        pattern = decl.pattern,
    );
    fs::write(out.join("semaprax_inline.rs"), wrapper)
        .expect("SPX-INLINE003 cannot write bindings");
    let (dir, archive) = if decl.owned.is_some() {
        (out.join(SDK), "semaprax_native_rust_owned_data_sdk")
    } else {
        (out.join(SDK).join("native"), "semaprax_native_rust_sdk")
    };
    println!("cargo:rustc-link-search=native={}", text(&dir));
    println!("cargo:rustc-link-lib=static={archive}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owned_inline_utf8_keeps_the_literal_matcher_and_types_both_wrappers() {
        let host = r#"semaprax! { mod packet; owned;
            private fn greeting() -> String { "雪🦀\n\r\t\0\x01\x7f\"\\$token:tt" }
            fn text() -> String { greeting() }
            fn copy(input: &[u8]) -> Vec<u8> { bytes_copy(input) }
        }"#;
        let decl = declaration::parse(host).unwrap();
        assert!(decl
            .source
            .contains(r#"fn greeting() -> string { "雪🦀\n\r\t\u{0}\u{1}\u{7f}\"\\$token:tt" }"#));
        assert_eq!(decl.pattern, decl.host_tokens.unwrap().to_string());
        let edited = declaration::parse(&host.replace(r"\0", r"\x00")).unwrap();
        assert_eq!(decl.source, edited.source);
        assert_ne!(decl.pattern, edited.pattern);
        let data = decl.owned.unwrap();
        assert!(data.utf8);
        let code = owned_exports(&decl.name, &data.functions, "$crate::__semaprax_sdk");
        assert!(!code.contains("greeting"));
        assert!(code.contains("self.0.spx_packet_dot_text()"));
        assert!(code.contains("Session::new()?.text()"));
        assert_eq!(
            code.matches("::core::result::Result<::std::string::String, CallError>")
                .count(),
            2
        );
        let hidden = declaration::parse(&host.replace("fn text()", "private fn text()")).unwrap();
        assert!(hidden.owned.unwrap().utf8);
    }

    #[test]
    fn owned_inline_session_constructs_once_and_dispatches_through_the_retained_sdk() {
        let decl = declaration::parse(
            "semaprax! { mod data_api; owned;
                private fn identity(x: i64) -> i64 { x }
                fn initial() -> i64 { identity(42) }
                fn copy_bytes(input: &[u8]) -> Vec<u8> { bytes_copy(input) }
            }",
        )
        .unwrap();
        assert!(!decl.owned.as_ref().unwrap().utf8);
        let functions = &decl.owned.as_ref().unwrap().functions;
        for root in ["self::__semaprax_sdk", "$crate::__semaprax_sdk"] {
            let code = owned_exports(&decl.name, functions, root);
            assert_eq!(code.matches("NativeRustOwnedDataSdk::new()").count(), 1);
            assert!(code.contains(&format!(
                "pub struct Session({root}::NativeRustOwnedDataSdk);"
            )));
            assert!(code.contains("self.0.spx_data_underscore_api_dot_initial()"));
            assert!(
                code.contains("self.0.spx_data_underscore_api_dot_copy_underscore_bytes(arg_0,)")
            );
            assert!(code.contains("Session::new()?.copy_bytes(arg_0,)"));
            assert!(!code.contains("identity"));
        }
    }
}
