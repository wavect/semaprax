//! Single-source transport and read-only previews. The public builder owns all tool and output authority.
use super::{option_value, BTreeMap, CliError, ExitCode, OsString, PathBuf};
use semaprax::diagnostic::Diagnostic;
use semaprax_native_rust_interop::{
    build_native_rust_sdk, preview_native_rust_sdk, preview_native_rust_sdk_call_plan_json,
    preview_native_rust_sdk_named_callbacks, preview_native_rust_sdk_rust_api,
    preview_project_native_rust_sdk, preview_project_native_rust_sdk_call_plan_json,
    preview_project_native_rust_sdk_named_callbacks, preview_project_native_rust_sdk_rust_api,
    NativeRustSdkExport, NativeRustSdkImport, NativeRustSdkOptions, NativeRustSdkPreview,
};
use serde_json::json;
use std::io::Read;
use std::path::Path;

// Match the public SDK's admission envelope before retaining selections or stdin.
const MAX_SOURCE: usize = 16_777_216;

fn select(list: &mut Vec<String>, limit: usize, value: OsString) -> Option<()> {
    let id = value.into_string().ok()?;
    if list.len() >= limit
        || id.len() > 128
        || !id.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'.' | b'-')
        })
        || list.contains(&id)
    {
        return None;
    }
    list.push(id);
    Some(())
}

enum Preview {
    Text,
    Json,
    RustHost,
    RustCallbacks,
    RustState,
}

enum Report {
    Signatures(Preview),
    CallPlan,
    RustApi,
    NamedCallbacks,
}

fn report_format(flag: &str) -> Option<Report> {
    match flag {
        "--json" => Some(Report::Signatures(Preview::Json)),
        "--rust-host" => Some(Report::Signatures(Preview::RustHost)),
        "--rust-callbacks" => Some(Report::Signatures(Preview::RustCallbacks)),
        "--rust-state" => Some(Report::Signatures(Preview::RustState)),
        "--rust-named" => Some(Report::NamedCallbacks),
        "--rust-api" => Some(Report::RustApi),
        "--call-plan" => Some(Report::CallPlan),
        _ => None,
    }
}

enum Destination {
    Build(PathBuf),
    Preview(Report),
}

fn parse(
    mut args: impl Iterator<Item = OsString>,
    preview: bool,
) -> Option<(NativeRustSdkOptions, Destination)> {
    let mut options = NativeRustSdkOptions {
        exports: Vec::new(),
        imports: Vec::new(),
        capabilities: Vec::new(),
    };
    let mut stdin = false;
    let mut output = None;
    let mut format = None;
    while let Some(flag) = args.next() {
        match flag.to_str()? {
            "--stdin" if !stdin => stdin = true,
            "--export" => select(&mut options.exports, 32, option_value(&mut args).ok()?)?,
            "--import" => select(&mut options.imports, 32, option_value(&mut args).ok()?)?,
            "--capability" => select(&mut options.capabilities, 64, option_value(&mut args).ok()?)?,
            flag if preview && format.is_none() => format = Some(report_format(flag)?),
            "--output" if !preview && output.is_none() => {
                output = Some(PathBuf::from(option_value(&mut args).ok()?));
            }
            _ => return None,
        }
    }
    if !stdin
        || options.exports.is_empty()
        || options
            .exports
            .iter()
            .any(|id| options.imports.contains(id))
    {
        return None;
    }
    let destination = if preview {
        Destination::Preview(format.unwrap_or(Report::Signatures(Preview::Text)))
    } else {
        Destination::Build(output.filter(|path| path.is_absolute())?)
    };
    Some((options, destination))
}

fn source(input: impl Read) -> Option<String> {
    let mut bytes = Vec::new();
    input
        .take(MAX_SOURCE as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.is_empty() || bytes.len() > MAX_SOURCE {
        return None;
    }
    String::from_utf8(bytes).ok()
}

fn signature_json(
    exports: &[NativeRustSdkExport],
    imports: &[NativeRustSdkImport],
) -> (Vec<serde_json::Value>, Vec<serde_json::Value>) {
    let exports = exports
        .iter()
        .map(|export| {
            json!({
                "callback": export.callback,
                "direct": export.direct,
                "encoded": export.encoded,
                "id": export.id,
            })
        })
        .collect::<Vec<_>>();
    let imports = imports
        .iter()
        .map(|import| {
            json!({
                "encoded": import.encoded,
                "failure_domain": import.failure_domain,
                "host": import.host.as_ref().map(|host| json!({
                    "callbacks": host.callbacks,
                    "functions": host.functions,
                    "name": host.name,
                })),
                "id": import.id,
            })
        })
        .collect::<Vec<_>>();
    (exports, imports)
}

fn preview_json(api: &NativeRustSdkPreview) -> String {
    let (exports, imports) = signature_json(&api.exports, &api.imports);
    json!({
        "capabilities": api.capabilities,
        "descriptor_digest": api.descriptor_digest,
        "exports": exports,
        "imports": imports,
        "module": api.module,
        "schema": "semaprax.native-rust-sdk-preview.v1",
        "source_revision": api.source_revision,
        "target_triple": api.target_triple,
    })
    .to_string()
}

fn preview_text(
    module: &str,
    target: &str,
    capabilities: &[String],
    exports: &[NativeRustSdkExport],
    imports: &[NativeRustSdkImport],
) -> String {
    let mut lines = vec![
        format!("{module} ({target})"),
        format!("capabilities [{}]", capabilities.join(", ")),
    ];
    for export in exports {
        lines.push(format!("export {}  {}", export.id, export.encoded));
        for signature in [&export.direct, &export.callback].into_iter().flatten() {
            lines.push(format!("  {signature}"));
        }
    }
    for import in imports {
        lines.push(format!("import {}  {}", import.id, import.encoded));
        if let Some(domain) = &import.failure_domain {
            lines.push(format!("  failure status {domain:?}"));
        }
        if let Some(host) = &import.host {
            lines.push(format!("  Functions.{}  {}", host.name, host.functions));
            lines.push(format!("  Callbacks.{}  {}", host.name, host.callbacks));
        }
    }
    lines.join("\n")
}

// Only the checked package renderer's trait declarations enter this module.
// Never splice in a display name, failure domain, source fragment or comment.
fn rust_host(imports: &[NativeRustSdkImport]) -> Option<String> {
    use std::fmt::Write as _;

    let mut output = String::from("use semaprax_generated_native_rust_sdk::");
    if imports.is_empty() {
        output.push_str("NativeRustSdkImports;");
    } else {
        output.push_str("{NativeRustSdkImportResult, NativeRustSdkImports};");
    }
    output.push_str("\n\npub struct Host;\n\nimpl NativeRustSdkImports for Host {\n");
    for import in imports {
        let signature = import.encoded.strip_suffix(';')?;
        writeln!(output, "    {signature} {{").ok()?;
        // Parameters are positional arg_N. Count only those in the parameter
        // list, keeping the complete declaration verbatim for later edits.
        let (_, tail) = signature.split_once("(&mut self")?;
        let (parameters, _) = tail.split_once(")->")?;
        for (index, _) in parameters.matches("arg_").enumerate() {
            writeln!(output, "        let _ = arg_{index};").ok()?;
        }
        output.push_str("        NativeRustSdkImportResult::HostFailure\n    }\n");
    }
    output.push('}');
    Some(output)
}

// The SDK preview has already resolved field names across both directions.
// Use only its FnMut scalar bounds, never a tail recovered from an ID.
fn rust_callbacks(imports: &[NativeRustSdkImport]) -> Result<String, ExitCode> {
    use std::fmt::Write as _;

    let unavailable = || {
        eprintln!("SPX-B112: --rust-callbacks requires imports with usable, unique Rust field names. Use --rust-host");
        ExitCode::FAILURE
    };
    if imports.is_empty() {
        return Err(unavailable());
    }
    let mut output = String::from(
        "use semaprax_generated_native_rust_sdk::{Callbacks, NativeRustSdkImportResult, NativeRustSdkImports};\n\npub fn callbacks() -> impl NativeRustSdkImports {\n    Callbacks {\n",
    );
    for import in imports {
        let host = import.host.as_ref().ok_or_else(unavailable)?;
        let (types, result) = host
            .callbacks
            .strip_prefix("FnMut(")
            .and_then(|bound| bound.split_once(")->"))
            .ok_or_else(|| CliError::ResultOutput.report())?;
        let args = types
            .split_terminator(',')
            .enumerate()
            .map(|(i, ty)| format!("arg_{i}: {ty}"))
            .collect::<Vec<_>>();
        let failed = |_| CliError::ResultOutput.report();
        writeln!(
            output,
            "        {}: |{}| -> {result} {{",
            host.name,
            args.join(", ")
        )
        .map_err(failed)?;
        for i in 0..args.len() {
            writeln!(output, "            let _ = arg_{i};").map_err(failed)?;
        }
        output.push_str("            NativeRustSdkImportResult::HostFailure\n        },\n");
    }
    output.push_str("    }\n}");
    Ok(output)
}

fn rust_state(imports: &[NativeRustSdkImport]) -> Result<String, ExitCode> {
    use std::fmt::Write as _;

    let Some(first) = imports.first() else {
        eprintln!("SPX-B112: --rust-state requires at least one import");
        return Err(ExitCode::FAILURE);
    };
    let qualified = first.host.is_none();
    let fields = if qualified {
        "QualifiedCallbacks"
    } else {
        "Callbacks"
    };
    let mut output = format!(
        "use semaprax_generated_native_rust_sdk::{{{fields}, NativeRustSdkImportResult, NativeRustSdkImports}};\n\n#[derive(Default)]\npub struct State {{}}\n\npub fn callbacks(state: &mut State) -> impl NativeRustSdkImports + '_ {{\n    {fields} {{\n"
    );
    // Only the package renderer's checked method, positional parameters and
    // result enter the template. The host naming decision covers all imports.
    let invalid = || CliError::ResultOutput.report();
    for import in imports {
        let (method, tail) = import
            .encoded
            .strip_prefix("fn ")
            .and_then(|s| s.strip_suffix(';'))
            .and_then(|s| s.split_once("(&mut self"))
            .ok_or_else(invalid)?;
        let (parameters, result) = tail.split_once(")->").ok_or_else(invalid)?;
        let name = match (qualified, &import.host) {
            (true, None) => method,
            (false, Some(host)) => host.name.as_str(),
            _ => return Err(invalid()),
        };
        write!(output, "        {name}: |state: &mut State").map_err(|_| invalid())?;
        if !parameters.is_empty() {
            output.push_str(", ");
            output.push_str(parameters.strip_prefix(',').ok_or_else(invalid)?);
        }
        writeln!(output, "| -> {result} {{").map_err(|_| invalid())?;
        output.push_str("            let _ = state;\n");
        for (index, _) in parameters.matches("arg_").enumerate() {
            writeln!(output, "            let _ = arg_{index};").map_err(|_| invalid())?;
        }
        output.push_str("            NativeRustSdkImportResult::HostFailure\n        },\n");
    }
    output.push_str("    }.with_state(state)\n}");
    Ok(output)
}

fn project_options(mut args: impl Iterator<Item = OsString>) -> Option<(PathBuf, Report)> {
    let mut manifest = None;
    let mut format = None;
    while let Some(flag) = args.next() {
        match flag.to_str()? {
            "--manifest-path" if manifest.is_none() => {
                manifest = Some(PathBuf::from(option_value(&mut args).ok()?));
            }
            flag if format.is_none() => format = Some(report_format(flag)?),
            _ => return None,
        }
    }
    Some((
        manifest?,
        format.unwrap_or(Report::Signatures(Preview::Text)),
    ))
}

pub(super) fn preview_project(args: impl Iterator<Item = OsString>) -> Result<String, ExitCode> {
    let (manifest, format) = project_options(args).ok_or_else(|| {
        eprintln!("SPX-B112: invalid Native Rust SDK preview-project options");
        ExitCode::from(2)
    })?;
    let failed = |diagnostics: Vec<Diagnostic>| {
        for diagnostic in diagnostics {
            if diagnostic.code == "SPX-J114" {
                eprintln!("{}: {}", diagnostic.code, diagnostic.message);
            } else {
                eprintln!(
                    "{}: Project Native Rust SDK preview failed",
                    diagnostic.code
                );
            }
        }
        ExitCode::FAILURE
    };
    let format = match format {
        Report::Signatures(format) => format,
        Report::CallPlan => {
            return preview_project_native_rust_sdk_call_plan_json(&manifest).map_err(failed)
        }
        Report::RustApi => {
            return preview_project_native_rust_sdk_rust_api(&manifest).map_err(failed)
        }
        Report::NamedCallbacks => {
            return preview_project_native_rust_sdk_named_callbacks(&manifest).map_err(failed)
        }
    };
    let api = preview_project_native_rust_sdk(&manifest).map_err(failed)?;
    match format {
        Preview::Text => Ok(format!(
            "{}\nproject_revision {}\nworkspace_revision {}\nsubject_digest {}\ndescriptor_digest {}",
            preview_text(&api.module, &api.target_triple, &api.capabilities, &api.exports, &api.imports),
            api.project_revision, api.workspace_revision, api.subject_digest, api.descriptor_digest,
        )),
        Preview::Json => {
            let (exports, imports) = signature_json(&api.exports, &api.imports);
            Ok(json!({
                "capabilities": api.capabilities,
                "descriptor_digest": api.descriptor_digest,
                "exports": exports,
                "imports": imports,
                "module": api.module,
                "project_revision": api.project_revision,
                "schema": "semaprax.project-native-rust-sdk-preview.v1",
                "subject_digest": api.subject_digest,
                "target_triple": api.target_triple,
                "workspace_revision": api.workspace_revision,
            }).to_string())
        }
        Preview::RustCallbacks => rust_callbacks(&api.imports),
        Preview::RustState => rust_state(&api.imports),
        Preview::RustHost => rust_host(&api.imports).ok_or_else(|| CliError::ResultOutput.report()),
    }
}

pub(super) fn run(args: impl Iterator<Item = OsString>, preview: bool) -> Result<String, ExitCode> {
    let (options, destination) = parse(args, preview).ok_or_else(|| {
        let mode = if preview { "preview" } else { "source" };
        eprintln!("SPX-B112: invalid Native Rust SDK {mode} options");
        ExitCode::from(2)
    })?;
    let text = source(std::io::stdin().lock()).ok_or_else(|| {
        eprintln!("SPX-B112: expected bounded UTF-8 source on stdin");
        ExitCode::FAILURE
    })?;
    let output = match destination {
        Destination::Preview(format) => {
            let failed = |diagnostics: Vec<Diagnostic>| {
                let code = diagnostics.first().map_or("SPX-B112", |error| error.code);
                eprintln!("{code}: Native Rust SDK preview failed");
                ExitCode::FAILURE
            };
            let path = Path::new("stdin.spx");
            let format = match format {
                Report::Signatures(format) => format,
                Report::CallPlan => {
                    return preview_native_rust_sdk_call_plan_json(&text, path, options)
                        .map_err(failed)
                }
                Report::RustApi => {
                    return preview_native_rust_sdk_rust_api(&text, path, options).map_err(failed)
                }
                Report::NamedCallbacks => {
                    return preview_native_rust_sdk_named_callbacks(&text, path, options)
                        .map_err(failed)
                }
            };
            let api = preview_native_rust_sdk(&text, path, options).map_err(failed)?;
            return match format {
                Preview::Text => Ok(preview_text(
                    &api.module,
                    &api.target_triple,
                    &api.capabilities,
                    &api.exports,
                    &api.imports,
                )),
                Preview::Json => Ok(preview_json(&api)),
                Preview::RustCallbacks => rust_callbacks(&api.imports),
                Preview::RustState => rust_state(&api.imports),
                Preview::RustHost => {
                    rust_host(&api.imports).ok_or_else(|| CliError::ResultOutput.report())
                }
            };
        }
        Destination::Build(output) => output,
    };
    let bundle = build_native_rust_sdk(&text, Path::new("stdin.spx"), options, &output).map_err(
        |diagnostics| {
            let code = diagnostics.first().map_or("SPX-B112", |error| error.code);
            eprintln!("{code}: Native Rust SDK source build failed");
            ExitCode::FAILURE
        },
    )?;
    let result = BTreeMap::from([
        ("crate_name", bundle.crate_name()),
        ("manifest_digest", bundle.manifest_digest()),
        ("schema", "semaprax.native-rust-sdk-result.v1"),
        ("target_triple", bundle.target_triple()),
    ]);
    serde_json::to_string(&result).map_err(|_| CliError::ResultOutput.report())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_reads_at_most_one_byte_past_limit() {
        let exact = std::io::repeat(b'a').take(MAX_SOURCE as u64);
        assert_eq!(source(exact).unwrap().len(), MAX_SOURCE);
        let mut long = std::io::repeat(b'b').take(MAX_SOURCE as u64 + 2);
        assert!(source(&mut long).is_none());
        assert_eq!(long.limit(), 1);
    }

    #[test]
    fn source_selection_counts_are_bounded_per_kind() {
        let path = if cfg!(windows) { r"C:\sdk" } else { "/sdk" };
        let mut args: Vec<OsString> = vec!["--stdin".into(), "--output".into(), path.into()];
        for (flag, n) in [("--export", 32), ("--import", 32), ("--capability", 64)] {
            for i in 0..n {
                args.extend([flag.into(), format!("{}.{i}", &flag[2..]).into()]);
            }
        }
        let parse_copy = |args: &[OsString]| parse(args.iter().cloned(), false);
        assert!(parse_copy(&args).is_some());
        for flag in ["--export", "--import", "--capability"] {
            args.extend([flag.into(), "extra".into()]);
            assert!(parse_copy(&args).is_none());
            args.truncate(args.len() - 2);
        }
    }
}
