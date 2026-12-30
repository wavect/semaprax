//! Offline Swift and Kotlin projections for checked SEMAPRAX scalar exports.
#![forbid(unsafe_code)]

mod kotlin;
mod native;
mod swift;

use semaprax::{codegen, diagnostic::Diagnostic, graph, hir, parse, wasm};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::io::Write;
use std::path::Path;

struct Export {
    id: String,
    name: String,
    symbol: String,
    // These are the only two host types. true selects Bool, false selects i64.
    params: Vec<bool>,
    boolean: bool,
}

fn diagnostic(d: Diagnostic) -> String {
    format!("{} {}", d.code, d.message)
}

fn scalar(ty: &hir::ResolvedType) -> Result<bool, String> {
    match ty {
        hir::ResolvedType::Bool => Ok(true),
        hir::ResolvedType::I64 => Ok(false),
        _ => Err("mobile exports require i64 or bool".into()),
    }
}

fn host_name(name: &str) -> bool {
    // Both facades quote identifiers. Keep generated bridge names and
    // inherited JVM object methods outside the exported namespace.
    name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !name.starts_with("spxCall")
        && !matches!(
            name,
            "equals"
                | "hashCode"
                | "toString"
                | "getClass"
                | "clone"
                | "finalize"
                | "notify"
                | "notifyAll"
                | "wait"
                | "self"
                | "init"
                | "deinit"
        )
}

type Files = Vec<(&'static str, String)>;

fn hex(bytes: &[u8]) -> String {
    let mut tag = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(tag, "{byte:02x}").unwrap();
    }
    tag
}

struct Projection {
    files: Files,
    description: Option<serde_json::Value>,
}

fn generate(
    path: &Path,
    source: &str,
    ids: &[String],
    describe: bool,
) -> Result<Projection, String> {
    let program = parse(source, path).map_err(diagnostic)?;
    let resolved = hir::resolve(&program).map_err(|errors| {
        errors
            .into_iter()
            .map(diagnostic)
            .collect::<Vec<_>>()
            .join("\n")
    })?;
    // Require the public scalar projection as well. This enforces explicit
    // identity, pure transitive code, arity and import restrictions before
    // emitting any native adapter. Only the native code is linked into apps.
    let wasm =
        wasm::emit_resolved_module_with_scalar_exports(&resolved, ids).map_err(diagnostic)?;
    let mut exports = Vec::new();
    let mut names = BTreeSet::new();
    let mut ids = ids.to_vec();
    ids.sort();
    for id in &ids {
        let f = resolved
            .functions
            .iter()
            .find(|f| f.id.as_str() == id)
            .ok_or("missing monomorphic export")?;
        if f.id == resolved.entrypoint {
            return Err("select a function other than the program entry point".into());
        }
        if !host_name(&f.name) || !names.insert(&f.name) {
            return Err(format!("unavailable mobile method name `{}`", f.name));
        }
        let params = f
            .params
            .iter()
            .map(|p| scalar(&p.ty))
            .collect::<Result<_, _>>()?;
        exports.push(Export {
            id: id.clone(),
            name: f.name.clone(),
            symbol: String::new(),
            params,
            boolean: scalar(&f.return_type)?,
        });
    }
    let c = codegen::emit_hir_c(&resolved).map_err(diagnostic)?;
    // Bind both halves of each call to the complete selection and implementation.
    // Different bodies with identical signatures must also fail to link.
    let mut hash = Sha256::new();
    hash.update(b"semaprax.example.mobile.v1\0");
    for part in [source, &c]
        .into_iter()
        .chain(ids.iter().map(String::as_str))
    {
        hash.update((part.len() as u64).to_le_bytes());
        hash.update(part.as_bytes());
    }
    let tag = hex(&hash.finalize());
    for (i, export) in exports.iter_mut().enumerate() {
        export.symbol = format!("spxCall{tag}x{i}");
    }
    let (header, implementation) = native::render(&exports, &c);
    let (kt, jni) = kotlin::render(&exports);
    // Describe the same checked HIR and selected ABI used to render the
    // callers. The CLI withholds this until all supplied files match.
    let description = describe.then(|| {
        let ty = |boolean| if boolean { "bool" } else { "i64" };
        let functions: Vec<_> = exports
            .iter()
            .map(|export| {
                serde_json::json!({
                    "stable_id": export.id,
                    "parameters": export.params.iter().copied().map(ty).collect::<Vec<_>>(),
                    "result": ty(export.boolean)
                })
            })
            .collect();
        serde_json::json!({
            "schema": "semaprax.mobile-description.v1",
            "source": format!("sha256:{}", hex(&Sha256::digest(source.as_bytes()))),
            "revision": graph::revision(&program),
            "module": program.module,
            "wasm": format!("sha256:{}", hex(&Sha256::digest(&wasm))),
            "functions": functions
        })
    });
    let files = vec![
        ("semaprax.h", header),
        ("semaprax.c", implementation),
        ("Semaprax.swift", swift::render(&exports)),
        ("Semaprax.kt", kt),
        ("jni.c", jni),
        (
            "consumer-rules.pro",
            "-keep class dev.semaprax.Semaprax { native <methods>; }\n".into(),
        ),
    ];
    Ok(Projection { files, description })
}

fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [mode, input, output, ids @ ..] = args.as_slice() else {
        return Err("expected generate|verify|describe FILE DIRECTORY STABLE_ID ...".into());
    };
    if !matches!(mode.as_str(), "generate" | "verify" | "describe") || ids.is_empty() {
        return Err("expected generate|verify|describe FILE DIRECTORY STABLE_ID ...".into());
    }
    let path = Path::new(input);
    let out = Path::new(output);
    let io = |error: std::io::Error| error.to_string();
    let source = fs::read_to_string(path).map_err(io)?;
    let Projection { files, description } = generate(path, &source, ids, mode == "describe")?;
    if fs::read(path).map_err(io)? != source.as_bytes() {
        return Err("source changed during generation".into());
    }
    // A private, trusted parent is required. Never overwrite an earlier build.
    if mode == "generate" {
        fs::create_dir(out).map_err(io)?;
        for (name, body) in &files {
            fs::File::create_new(out.join(name))
                .and_then(|mut file| file.write_all(body.as_bytes()))
                .map_err(io)?;
        }
    }
    if !out.symlink_metadata().map_err(io)?.is_dir()
        || fs::read_dir(out).map_err(io)?.count() != files.len()
    {
        return Err("unexpected mobile binding inventory".into());
    }
    for (name, body) in files {
        let file = out.join(name);
        let meta = file.symlink_metadata().map_err(io)?;
        if !meta.is_file()
            || meta.len() != body.len() as u64
            || fs::read(file).map_err(io)? != body.as_bytes()
        {
            return Err(format!("stale mobile binding {name}"));
        }
    }
    if fs::read(path).map_err(io)? != source.as_bytes() {
        return Err("source changed during verification".into());
    }
    if let Some(report) = description {
        println!("{report}");
    }
    Ok(())
}

fn main() {
    if let Err(message) = run() {
        eprintln!("mobile-bindings: {message}");
        std::process::exit(1);
    }
}
