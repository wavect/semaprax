//! Current-host signature projection. No prepared artifact leaves Phase A.
use super::*;

/// Descriptive signatures only. A build checks its original inputs again.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeRustSdkPreview {
    pub module: String,
    pub source_revision: String,
    pub descriptor_digest: String,
    pub target_triple: String,
    pub capabilities: Vec<String>,
    pub exports: Vec<NativeRustSdkExport>,
    pub imports: Vec<NativeRustSdkImport>,
}

/// Generated method declarations without bodies, in selected stable-ID order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeRustSdkExport {
    pub id: String,
    pub encoded: String,
    pub direct: Option<String>,
    pub callback: Option<String>,
}

/// The mandatory trait method and optional ordinary host field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeRustSdkImport {
    pub id: String,
    pub encoded: String,
    pub failure_domain: Option<String>,
    pub host: Option<NativeRustSdkHostField>,
}

/// Field name and exact closure bounds in the two generated host types.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeRustSdkHostField {
    pub name: String,
    pub functions: String,
    pub callbacks: String,
}

/// Checks an ordinary single source and previews its selected Rust SDK API.
/// The path labels diagnostics. No tools, files or publication are required.
pub fn preview_native_rust_sdk(
    source: &str,
    source_path: &Path,
    options: NativeRustSdkOptions,
) -> Result<NativeRustSdkPreview, Vec<Diagnostic>> {
    let preview = source_signatures(source, source_path, options)?;
    let facts = preview.descriptor;
    let (exports, imports) = signatures(&facts);
    Ok(NativeRustSdkPreview {
        module: facts.module,
        source_revision: facts.source_revision,
        descriptor_digest: preview.digest,
        target_triple: facts.target,
        capabilities: preview.capabilities,
        exports,
        imports,
    })
}

fn source_signatures(
    source: &str,
    source_path: &Path,
    options: NativeRustSdkOptions,
) -> Result<call_plan::PreviewFacts, Vec<Diagnostic>> {
    let (preview, ()) = source_preview(source, source_path, options, |program, spec| {
        crate::implementation::prepare_native_rust_interop(program, spec).map(|p| (p, ()))
    })?;
    Ok(preview)
}

/// Render one editable, fail-closed Rust callback module without running tools.
pub fn preview_native_rust_sdk_named_callbacks(
    source: &str,
    source_path: &Path,
    options: NativeRustSdkOptions,
) -> Result<String, Vec<Diagnostic>> {
    named_callbacks(&source_signatures(source, source_path, options)?.descriptor)
}

// Use the checked descriptor directly. Neither preview strings nor raw source
// spellings are Rust tokens. The full selection determines every host name.
pub(in crate::public_sdk) fn named_callbacks(
    facts: &DescriptorFacts,
) -> Result<String, Vec<Diagnostic>> {
    if facts.imports.is_empty() {
        return Err(vec![sdk_error(
            "Named callbacks require at least one import",
        )]);
    }
    validate_callback_args(facts).map_err(|error| vec![error])?;
    let aliases = host_names(facts);
    let host = if aliases.is_some() {
        "Callbacks"
    } else {
        "QualifiedCallbacks"
    };
    let mut output = format!(
        "use semaprax_generated_native_rust_sdk::{{callback_args, {host}, NativeRustSdkImportResult, NativeRustSdkImports}};\n\npub fn callbacks() -> impl NativeRustSdkImports {{\n    {host} {{\n"
    );
    for (i, import) in facts.imports.iter().enumerate() {
        let name = aliases
            .as_ref()
            .map_or(import.public_method.as_str(), |names| names[i]);
        writeln!(
            output,
            "        {name}: callback_args::{name}::bind(|args| -> NativeRustSdkImportResult<{}> {{",
            import.result.rust()
        ).expect("writing generated Rust cannot fail");
        if import.parameters.is_empty() {
            output.push_str("            let _ = args;\n");
        }
        for param in &import.parameters {
            writeln!(
                output,
                "            let _: {} = args.{};",
                param.ty.rust(),
                named_field(&param.name)
            )
            .expect("writing generated Rust cannot fail");
        }
        output.push_str("            NativeRustSdkImportResult::HostFailure\n        }),\n");
    }
    output.push_str("    }\n}");
    Ok(output)
}

/// Inspect named calls, batch capacity and callback fields without building an SDK.
/// The returned text has no final newline.
pub fn preview_native_rust_sdk_rust_api(
    source: &str,
    source_path: &Path,
    options: NativeRustSdkOptions,
) -> Result<String, Vec<Diagnostic>> {
    let (preview, counts) = source_preview(
        source,
        source_path,
        options,
        crate::implementation::prepare_source_call_plan,
    )?;
    rust_api(preview, counts)
}

fn rust_fields(params: &[Parameter]) -> String {
    params
        .iter()
        .map(|p| format!("{}:{}", named_field(&p.name), p.ty.rust()))
        .collect::<Vec<_>>()
        .join(", ")
}

// Bind the same names and bounds as the generated modules. Host aliases
// depend on the complete selection, even for an unrelated third import.
pub(in crate::public_sdk) fn rust_api(
    preview: call_plan::PreviewFacts,
    counts: [u16; MAX_EXPORTS],
) -> Result<String, Vec<Diagnostic>> {
    use semaprax::diagnostic::terminal_field;
    let facts = &preview.descriptor;
    validate_bounds(facts, &counts)
        .and_then(|_| validate_named(facts))
        .and_then(|_| validate_callback_args(facts))
        .map_err(|error| vec![error])?;
    let mut output = format!(
        "Rust API {} {} {}\ncapabilities [{}]",
        terminal_field(&facts.module),
        facts.target,
        preview.digest,
        preview.capabilities.join(", ")
    );
    for (export, bound) in facts.exports.iter().zip(counts) {
        let name = direct_name(facts, &export.id).unwrap_or(&export.public_method);
        write!(
            output,
            "\nexport {} named::{name} {{{}}} -> {} batch::{name} ",
            export.id,
            rust_fields(&export.parameters),
            export.result.rust()
        )
        .expect("writing to a String cannot fail");
        if bound == INCONCLUSIVE {
            output.push_str("crossings=? fresh=?");
        } else {
            let fresh = crate::implementation::MAX_CALLS_PER_BRIDGE as u16 / bound;
            write!(output, "crossings<={bound} fresh<={fresh}")
                .expect("writing to a String cannot fail");
        }
    }
    let aliases = host_names(facts);
    for (i, import) in facts.imports.iter().enumerate() {
        let (host, name) = match &aliases {
            Some(names) => ("Callbacks", names[i]),
            None => ("QualifiedCallbacks", import.public_method.as_str()),
        };
        write!(
            output,
            "\nimport {} {host}.{name} callback_args::{name} {{{}}} -> {} failure=",
            import.id,
            rust_fields(&import.parameters),
            import.result.rust()
        )
        .expect("writing to a String cannot fail");
        match &import.failure_domain {
            Some(domain) => write!(output, "status({})", terminal_field(domain))
                .expect("writing to a String cannot fail"),
            None => output.push_str("infallible"),
        }
    }
    Ok(output)
}

/// Preview source parameter names and a conservative crossing bound per
/// selected export. Returns compact JSON without a trailing newline.
pub fn preview_native_rust_sdk_call_plan_json(
    source: &str,
    source_path: &Path,
    options: NativeRustSdkOptions,
) -> Result<String, Vec<Diagnostic>> {
    let (preview, counts) = source_preview(
        source,
        source_path,
        options,
        crate::implementation::prepare_source_call_plan,
    )?;
    preview.call_plan(counts, None)
}

fn source_preview<T>(
    source: &str,
    source_path: &Path,
    options: NativeRustSdkOptions,
    prepare: call_plan::Prepare<crate::ast::Program, T>,
) -> Result<(call_plan::PreviewFacts, T), Vec<Diagnostic>> {
    let program = build::check_source(source, source_path)?;
    let (options, target) = build::selection(options).map_err(|e| vec![e])?;
    let (revision, spec) = build::source_spec(&program, target, &options).map_err(|e| vec![e])?;
    let (prepared, extra) = prepare(&program, spec.as_bytes())?;
    let facts = descriptor::parse_descriptor(
        prepared.descriptor().as_bytes(),
        &program.module,
        &revision,
        target,
        &options,
    )
    .map_err(|e| vec![e])?;
    Ok((
        call_plan::PreviewFacts {
            descriptor: facts,
            digest: prepared.descriptor_digest().to_owned(),
            capabilities: options.capabilities,
        },
        extra,
    ))
}

pub(in crate::public_sdk) fn signatures(
    facts: &DescriptorFacts,
) -> (Vec<NativeRustSdkExport>, Vec<NativeRustSdkImport>) {
    let exports = facts
        .exports
        .iter()
        .map(|export| {
            let direct = direct_name(facts, &export.id);
            NativeRustSdkExport {
                id: export.id.clone(),
                encoded: export_signature(export, None),
                direct: direct.map(|name| export_signature(export, Some(name))),
                callback: direct.and_then(|name| callback_signature(facts, name, export)),
            }
        })
        .collect();
    let names = host_names(facts);
    let imports = facts
        .imports
        .iter()
        .enumerate()
        .map(|(index, import)| NativeRustSdkImport {
            id: import.id.clone(),
            encoded: import_signature(import),
            failure_domain: import.failure_domain.clone(),
            host: names.as_ref().map(|names| NativeRustSdkHostField {
                name: names[index].to_owned(),
                functions: host_bound(import, HostStyle::Functions),
                callbacks: host_bound(import, HostStyle::Callbacks),
            }),
        })
        .collect();
    (exports, imports)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIXED: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/calculator-rust/functions/math.spx"
    ));

    fn options() -> NativeRustSdkOptions {
        NativeRustSdkOptions {
            exports: vec!["calculator.apply".into()],
            imports: vec!["host.adjust".into(), "host.double".into()],
            capabilities: vec!["host.math".into()],
        }
    }

    fn preview(
        source: &str,
        options: NativeRustSdkOptions,
    ) -> Result<NativeRustSdkPreview, Vec<Diagnostic>> {
        let start = test_build_snapshot();
        let calls = authority::BUILD_ENTRIES.get();
        let result = crate::preview_native_rust_sdk(source, Path::new("memory.spx"), options);
        assert_eq!(authority::BUILD_ENTRIES.get(), calls);
        assert_eq!(test_build_snapshot(), start);
        result
    }

    // Use the ordinary package renderer as a separate consumer of Phase A.
    fn generated(
        source: &str,
        options: &NativeRustSdkOptions,
        api: &NativeRustSdkPreview,
    ) -> String {
        let program = semaprax::check(source, Path::new("memory.spx")).unwrap();
        let target = target_triple().unwrap();
        let revision = domain_digest(
            SOURCE_DOMAIN,
            semaprax::format::canonical(&program).as_bytes(),
        );
        let spec = descriptor::canonical_spec(&program.module, &revision, target, options).unwrap();
        let prepared =
            crate::implementation::prepare_native_rust_interop(&program, spec.as_bytes()).unwrap();
        let bytes = prepared.descriptor().as_bytes();
        assert_eq!(
            api.descriptor_digest,
            domain_digest(DESCRIPTOR_DOMAIN, bytes)
        );
        assert_eq!(api.source_revision, revision);
        assert_eq!(api.target_triple, target);
        let facts =
            descriptor::parse_descriptor(bytes, &program.module, &revision, target, options)
                .unwrap();
        render_package_sources(&facts, &options.capabilities, &[], None).lib_rs
    }

    #[test]
    fn preview_native_rust_sdk_matches_mixed_package_and_omissions() {
        let mut selection = options();
        let api = preview(MIXED, selection.clone()).unwrap();
        let lib = generated(MIXED, &selection, &api);
        selection.imports.reverse();
        assert_eq!(api, preview(MIXED, selection).unwrap());
        assert_eq!(api.module, "calculator.functions");
        assert_eq!(api.capabilities, ["host.math"]);
        assert_eq!(api.exports.len(), 1);
        let export = &api.exports[0];
        assert_eq!(export.id, "calculator.apply");
        assert_eq!(export.encoded, "pub fn spx_calculator_dot_apply(&mut self,arg_0: i64)->Result<i64,NativeRustSdkCallError>");
        assert_eq!(
            export.direct.as_deref(),
            Some("pub fn apply(&mut self,arg_0: i64)->Result<i64,NativeRustSdkCallError>")
        );
        assert_eq!(export.callback.as_deref(), Some("pub fn apply_callback(&mut self)->impl FnMut(i64,)->Result<i64,NativeRustSdkCallError> + '_"));
        for signature in [
            &export.encoded,
            export.direct.as_ref().unwrap(),
            export.callback.as_ref().unwrap(),
        ] {
            assert!(lib.contains(&format!("{signature}{{")));
        }
        assert_eq!(api.imports.len(), 2);
        for (i, (name, domain, bound)) in [
            (
                "adjust",
                Some("host.math.v1"),
                "FnMut(i64,)->Result<i64,ImportError>",
            ),
            ("double", None, "FnMut(i64,)->i64"),
        ]
        .into_iter()
        .enumerate()
        {
            let import = &api.imports[i];
            assert_eq!(import.id, format!("host.{name}"));
            assert_eq!(import.failure_domain.as_deref(), domain);
            assert!(lib.contains(&import.encoded));
            assert_eq!(
                import.encoded,
                format!(
                    "fn spx_host_dot_{name}(&mut self,arg_0: i64)->NativeRustSdkImportResult<i64>;"
                )
            );
            let host = import.host.as_ref().unwrap();
            assert_eq!(host.name, name);
            assert_eq!(host.functions, bound);
            assert_eq!(
                host.callbacks,
                "FnMut(i64,)->NativeRustSdkImportResult<i64>"
            );
            assert!(lib.contains(&format!("pub {name}:F{i},")));
            for bound in [&host.functions, &host.callbacks] {
                assert!(lib.contains(&format!("F{i}:{bound},")));
            }
        }

        let source = MIXED.replace("host.double", "host.apply");
        let mut collision = options();
        collision.imports[1] = "host.apply".into();
        let api = preview(&source, collision.clone()).unwrap();
        let lib = generated(&source, &collision, &api);
        assert!(api.exports[0].direct.is_none() && api.exports[0].callback.is_none());
        assert!(api
            .imports
            .iter()
            .all(|i| i.host.is_none() && lib.contains(&i.encoded)));
        assert!(lib.contains(&api.exports[0].encoded));
        for omitted in [
            "pub fn apply(",
            "pub fn apply_callback(",
            "pub struct Functions",
            "pub struct Callbacks",
        ] {
            assert!(!lib.contains(omitted));
        }
    }

    #[test]
    fn preview_native_rust_sdk_refuses_invalid_intent_without_build() {
        let mut invalid = options();
        invalid.exports.clear();
        assert_eq!(preview(MIXED, invalid).unwrap_err()[0].code, "SPX-B112");
        let mut missing = options();
        assert_eq!(missing.imports.pop().as_deref(), Some("host.double"));
        let mut unknown = options();
        unknown.exports[0] = "calculator.absent".into();
        let mut missing_capability = options();
        missing_capability.capabilities.clear();
        let mut extra = options();
        extra.capabilities.push("host.other".into());
        for selection in [missing, unknown, missing_capability, extra] {
            assert_eq!(preview(MIXED, selection).unwrap_err()[0].code, "SPX-B107");
        }
        let source = r#"module words;
@id("words.high") fn high() -> u32 { 4294967295u32 }
@id("words.main") fn main() -> i64 { 0 }
"#;
        let errors = preview(
            source,
            NativeRustSdkOptions {
                exports: vec!["words.high".into()],
                imports: vec![],
                capabilities: vec![],
            },
        )
        .unwrap_err();
        assert_eq!(errors[0].code, "SPX-B107");
        assert!(errors[0]
            .message
            .contains("scalar value signature required"));
    }
}
