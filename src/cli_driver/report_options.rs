use super::*;
use semaprax::{assurance_manifest, assurance_policy};

pub(super) fn workspace_analysis_target_kind(
    command: &str,
    value: &str,
) -> Result<workspace_analysis::WorkspaceAnalysisTargetKind, u8> {
    match value {
        "declaration" => Ok(workspace_analysis::WorkspaceAnalysisTargetKind::Declaration),
        "capability" => Ok(workspace_analysis::WorkspaceAnalysisTargetKind::Capability),
        _ => {
            eprintln!("{command} target kind must be `declaration` or `capability`");
            Err(2)
        }
    }
}

pub(super) fn workspace_context_options(
    args: &[String],
) -> Result<workspace_analysis::WorkspaceContextOptions, u8> {
    let mut direction = workspace_analysis::WorkspaceAnalysisDirection::Both;
    let mut depth = 4usize;
    let mut max_bytes = 1024 * 1024usize;
    let mut max_nodes = 1024usize;
    let mut seen = std::collections::BTreeSet::new();
    let mut index = 5usize;
    while index < args.len() {
        let option = args[index].as_str();
        if !matches!(
            option,
            "--direction" | "--depth" | "--max-bytes" | "--max-nodes"
        ) {
            eprintln!("unknown workspace-context option `{option}`");
            return Err(2);
        }
        if !seen.insert(option.to_owned()) {
            eprintln!("duplicate workspace-context option `{option}`");
            return Err(2);
        }
        let value = args.get(index + 1).ok_or_else(|| {
            eprintln!("workspace-context option `{option}` requires a value");
            2
        })?;
        match option {
            "--direction" => {
                direction = match value.as_str() {
                    "forward" => workspace_analysis::WorkspaceAnalysisDirection::Forward,
                    "reverse" => workspace_analysis::WorkspaceAnalysisDirection::Reverse,
                    "both" => workspace_analysis::WorkspaceAnalysisDirection::Both,
                    _ => {
                        eprintln!("unknown workspace-context direction `{value}`");
                        return Err(2);
                    }
                };
            }
            "--depth" => depth = workspace_analysis_number("workspace-context", option, value)?,
            "--max-bytes" => {
                max_bytes = workspace_analysis_number("workspace-context", option, value)?;
            }
            "--max-nodes" => {
                max_nodes = workspace_analysis_number("workspace-context", option, value)?;
            }
            _ => unreachable!("closed workspace-context option table"),
        }
        index += 2;
    }
    workspace_analysis::WorkspaceContextOptions::new(direction, depth, max_bytes, max_nodes)
        .map_err(|error| {
            eprintln!("{error}");
            2
        })
}

pub(super) fn workspace_impact_options(
    args: &[String],
) -> Result<workspace_analysis::WorkspaceImpactOptions, u8> {
    let mut depth = 16usize;
    let mut max_bytes = 1024 * 1024usize;
    let mut max_nodes = 1024usize;
    let mut seen = std::collections::BTreeSet::new();
    let mut index = 5usize;
    while index < args.len() {
        let option = args[index].as_str();
        if !matches!(option, "--depth" | "--max-bytes" | "--max-nodes") {
            eprintln!("unknown workspace-impact option `{option}`");
            return Err(2);
        }
        if !seen.insert(option.to_owned()) {
            eprintln!("duplicate workspace-impact option `{option}`");
            return Err(2);
        }
        let value = args.get(index + 1).ok_or_else(|| {
            eprintln!("workspace-impact option `{option}` requires a value");
            2
        })?;
        let value = workspace_analysis_number("workspace-impact", option, value)?;
        match option {
            "--depth" => depth = value,
            "--max-bytes" => max_bytes = value,
            "--max-nodes" => max_nodes = value,
            _ => unreachable!("closed workspace-impact option table"),
        }
        index += 2;
    }
    workspace_analysis::WorkspaceImpactOptions::new(depth, max_bytes, max_nodes).map_err(|error| {
        eprintln!("{error}");
        2
    })
}

pub(super) fn workspace_analysis_number(
    command: &str,
    option: &str,
    value: &str,
) -> Result<usize, u8> {
    if value.is_empty()
        || !value.bytes().all(|byte| byte.is_ascii_digit())
        || (value.len() > 1 && value.starts_with('0'))
    {
        eprintln!("{command} option `{option}` requires a canonical nonnegative integer");
        return Err(2);
    }
    value.parse::<usize>().map_err(|_| {
        eprintln!("{command} option `{option}` requires a canonical nonnegative integer");
        2
    })
}

pub(super) fn impact_options(args: &[String]) -> Result<impact::SemanticImpactOptions, u8> {
    let mut depth = 1usize;
    let mut max_bytes = 64 * 1024;
    let mut max_nodes = 256usize;
    let mut seen = std::collections::BTreeSet::new();
    let mut index = 3usize;
    while index < args.len() {
        let option = args[index].as_str();
        if !matches!(option, "--depth" | "--max-bytes" | "--max-nodes") {
            eprintln!("unknown impact option `{option}`");
            return Err(2);
        }
        if !seen.insert(option.to_owned()) {
            eprintln!("duplicate impact option `{option}`");
            return Err(2);
        }
        let value = args.get(index + 1).ok_or_else(|| {
            eprintln!("impact option `{option}` requires a value");
            2
        })?;
        let value = impact_number(option, value)?;
        match option {
            "--depth" => depth = value,
            "--max-bytes" => max_bytes = value,
            "--max-nodes" => max_nodes = value,
            _ => unreachable!("closed impact option table"),
        }
        index += 2;
    }
    impact::SemanticImpactOptions::new(depth, max_bytes, max_nodes).map_err(|error| {
        eprintln!("{error}");
        2
    })
}

pub(super) fn impact_number(option: &str, value: &str) -> Result<usize, u8> {
    if value.is_empty()
        || !value.bytes().all(|byte| byte.is_ascii_digit())
        || (value.len() > 1 && value.starts_with('0'))
    {
        eprintln!("impact option `{option}` requires a canonical nonnegative integer");
        return Err(2);
    }
    value.parse::<usize>().map_err(|_| {
        eprintln!("impact option `{option}` requires a canonical nonnegative integer");
        2
    })
}

pub(super) fn openapi_options(
    args: &[String],
) -> Result<(Vec<String>, openapi::OpenApiOptions), u8> {
    let mut functions = Vec::new();
    let mut max_bytes = None;
    let mut seen = std::collections::BTreeSet::new();
    let mut index = 2usize;
    while index < args.len() {
        let option = args[index].as_str();
        if !matches!(option, "--function" | "--max-bytes") {
            eprintln!("unknown openapi option `{option}`");
            return Err(2);
        }
        if option == "--max-bytes" && !seen.insert(option.to_owned()) {
            eprintln!("duplicate openapi option `{option}`");
            return Err(2);
        }
        // A selection is free text, so only the leading-dash filter keeps a
        // value-less `--function` from adopting the following flag and silently
        // discarding the byte budget behind it. `--max-bytes` stays unfiltered:
        // its canonical integer grammar already refuses a `-` value, and does so
        // with the more precise malformed-number diagnostic.
        let value = args
            .get(index + 1)
            .filter(|value| option != "--function" || !value.starts_with('-'))
            .ok_or_else(|| {
                eprintln!("openapi option `{option}` requires a value");
                2
            })?;
        match option {
            "--function" => {
                if value.is_empty() {
                    eprintln!("openapi option `--function` requires a function name or stable id");
                    return Err(2);
                }
                functions.push(value.clone());
            }
            _ => max_bytes = Some(openapi_number(option, value)?),
        }
        index += 2;
    }
    if functions.is_empty() {
        eprintln!("openapi requires at least one --function <name|stable-id> selection");
        return Err(2);
    }
    let options = openapi::OpenApiOptions::new(
        max_bytes.unwrap_or_else(|| openapi::OpenApiOptions::default().max_bytes),
    )
    .map_err(|error| {
        eprintln!("{error}");
        2
    })?;
    Ok((functions, options))
}

pub(super) fn openapi_compat_options(args: &[String]) -> Result<openapi::OpenApiOptions, u8> {
    let mut max_bytes = None;
    let mut seen = std::collections::BTreeSet::new();
    let mut index = 3usize;
    while index < args.len() {
        let option = args[index].as_str();
        if !matches!(option, "--max-bytes") {
            eprintln!("unknown openapi-compat option `{option}`");
            return Err(2);
        }
        if !seen.insert(option.to_owned()) {
            eprintln!("duplicate openapi-compat option `{option}`");
            return Err(2);
        }
        let value = args.get(index + 1).ok_or_else(|| {
            eprintln!("openapi-compat option `{option}` requires a value");
            2
        })?;
        max_bytes = Some(openapi_number(option, value)?);
        index += 2;
    }
    openapi::OpenApiOptions::new(
        max_bytes.unwrap_or_else(|| openapi::OpenApiOptions::default().max_bytes),
    )
    .map_err(|error| {
        eprintln!("{error}");
        2
    })
}

pub(super) fn openapi_number(option: &str, value: &str) -> Result<usize, u8> {
    if value.is_empty()
        || !value.bytes().all(|byte| byte.is_ascii_digit())
        || (value.len() > 1 && value.starts_with('0'))
    {
        eprintln!("openapi option `{option}` requires a canonical nonnegative integer");
        return Err(2);
    }
    value.parse::<usize>().map_err(|_| {
        eprintln!("openapi option `{option}` requires a canonical nonnegative integer");
        2
    })
}

#[path = "report_options/fixtures.rs"]
mod fixtures;
#[path = "report_options/guided.rs"]
mod guided;
#[path = "report_options/instances.rs"]
mod instances;

pub(super) fn run_properties(args: &[String]) -> Result<(), u8> {
    use super::declared_tests::case_timeout;
    let mut args = args;
    let (mut budget, rest);
    budget = None;
    if args.iter().any(|argument| argument == case_timeout::OPTION) {
        let (limit_ms, others) = case_timeout::limit("properties", args)?;
        let limit = std::time::Duration::from_millis(limit_ms);
        budget = Some(semaprax::declared_inputs::CaseBudget::new(limit));
        rest = others;
        args = &rest;
    }
    let path = required_path(args, 1)?;
    if args.get(2).is_some_and(|s| s == "--fixtures") {
        if budget.is_some() {
            eprintln!("properties --fixtures accepts only the request's deterministic step limit");
            return Err(2);
        }
        return fixtures::run(&path, &args[3..]);
    }
    if args.get(2).is_some_and(|s| s == "--instance") {
        return instances::run(&path, &args[2..], budget.as_ref());
    }
    if args.get(2).is_some_and(|s| s == "--guided") {
        return guided::run(&path, &args[3..], budget.as_ref());
    }
    let mut strict = false;
    let mut brief = false;
    let mut plain = args[..2].to_vec();
    let mut rest = args[2..].iter();
    while let Some(option) = rest.next() {
        match option.as_str() {
            "--strict" => strict = true,
            "--brief" if brief => {
                eprintln!("duplicate properties option `--brief`");
                return Err(2);
            }
            "--brief" => brief = true,
            _ => {
                plain.push(option.clone());
                // Leave each value with its option, even a malformed value.
                plain.extend(rest.next().cloned());
            }
        }
    }
    let options = property_options(&plain)?;
    let report = match &budget {
        Some(budget) => properties::generate_within(&path, &options, budget),
        None => properties::generate(&path, &options),
    }
    .map_err(|errors| report(&errors, false))?;
    if brief {
        let compact = brief_properties(&report)
            .filter(|text| text.len() <= options.max_bytes)
            .ok_or_else(|| {
                eprintln!("cannot render bounded properties summary");
                2
            })?;
        println!("{compact}");
    } else {
        println!("{report}");
    }
    // Always decide from the original report, including truncated coverage.
    // A function that had no time to finish fails the run without `--strict`.
    let (mode, failures) = if strict {
        ("properties --strict", properties::strict_failures(&report))
    } else {
        ("properties", properties::timeout_failures(&report))
    };
    for failure in &failures {
        eprintln!("{mode}: {failure}");
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(1)
    }
}

/// Project only the live bounded report. In particular, keep the exact
/// failing input and result, including empty strings and nested carriers.
fn brief_properties(report: &str) -> Option<String> {
    use serde_json::{json, Value};

    let mut full: Value = serde_json::from_str(report).ok()?;
    let functions = full.get_mut("functions")?.as_array_mut()?;
    for function in functions {
        let fields = function.as_object_mut()?;
        if let Some(ensures) = fields.get_mut("ensures") {
            *ensures = Value::from(ensures.as_array()?.len());
        }
        fields.retain(|key, value| match key.as_str() {
            "stable_id"
            | "outcome"
            | "reason"
            | "ensures"
            | "cases_attempted"
            | "discharged_cases"
            | "filtered_cases"
            | "runtime_failures"
            | "runtime_reasons"
            | "boundary_cases"
            | "boundary_held"
            | "boundary_runtime_failures" => true,
            "counterexample" => !value.is_null(),
            _ => false,
        });
    }
    let mut brief = json!({
        "schema": "semaprax.properties-brief.v1",
        "sha256": full["source"]["sha256"],
        "seed": full["seed"],
        "summary": full["summary"],
        "truncation": full["truncation"],
        "functions": full["functions"].take(),
    });
    if let Some(limit) = full["limits"].get("case_timeout_ms") {
        brief["case_timeout_ms"] = limit.clone();
    }
    Some(brief.to_string())
}

pub(super) fn property_options(args: &[String]) -> Result<properties::PropertyTestOptions, u8> {
    let mut max_cases = properties::PropertyTestOptions::default().max_cases;
    let mut max_functions = properties::PropertyTestOptions::default().max_functions;
    let mut max_bytes = properties::PropertyTestOptions::default().max_bytes;
    let mut seed = properties::PropertyTestOptions::default().seed;
    let mut seen = std::collections::BTreeSet::new();
    let mut index = 2usize;
    while index < args.len() {
        let option = args[index].as_str();
        if !matches!(
            option,
            "--max-cases" | "--max-functions" | "--max-bytes" | "--seed"
        ) {
            eprintln!("unknown properties option `{option}`");
            return Err(2);
        }
        if !seen.insert(option.to_owned()) {
            eprintln!("duplicate properties option `{option}`");
            return Err(2);
        }
        let value = args.get(index + 1).ok_or_else(|| {
            eprintln!("properties option `{option}` requires a value");
            2
        })?;
        match option {
            "--seed" => seed = property_seed(option, value)?,
            _ => {
                let number = property_number(option, value)?;
                match option {
                    "--max-cases" => max_cases = number,
                    "--max-functions" => max_functions = number,
                    "--max-bytes" => max_bytes = number,
                    _ => unreachable!("closed properties option table"),
                }
            }
        }
        index += 2;
    }
    properties::PropertyTestOptions::new(max_cases, max_functions, max_bytes, seed).map_err(
        |error| {
            eprintln!("{error}");
            2
        },
    )
}

pub(super) fn inline_views_selected(args: &[String]) -> bool {
    args.get(2).is_some_and(|option| option == "--inline-views")
}

/// Print the checked core source, or its JSON report with `--json`.
/// Read-only: nothing but the named source is opened.
pub(super) fn run_inline_views(args: &[String]) -> Result<(), u8> {
    let path = required_path(args, 1)?;
    let json = match args.get(3..).unwrap_or_default() {
        [] => false,
        [option] if option == "--json" => true,
        _ => {
            eprintln!("hygienic-gen --inline-views accepts only an optional trailing `--json`");
            return Err(2);
        }
    };
    use std::io::Read;
    let mut source = String::new();
    std::fs::File::open(&path)
        .and_then(|input| input.take(1_048_577).read_to_string(&mut source))
        .map_err(|error| {
            report(
                &[Diagnostic::io(
                    "SPX-I001",
                    format!("cannot read {}: {error}", path.display()),
                )],
                json,
            )
        })?;
    // Plain `report`: an expansion error may locate the lowered core, so no
    // edit of the authored source is attached to it.
    let expansion =
        semaprax::inline_views::expand(&source, &path).map_err(|errors| report(&errors, json))?;
    if json {
        return publish_line(&expansion.report).map_err(lost_report);
    }
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(expansion.source.as_bytes())
        .and_then(|()| stdout.flush())
        .map_err(lost_report)
}

pub(super) fn hygienic_options(args: &[String]) -> Result<hygienic::HygienicGenOptions, u8> {
    let mut templates: Vec<hygienic::Template> = Vec::new();
    let mut max_bytes = hygienic::HygienicGenOptions::default().max_bytes();
    let mut seen = std::collections::BTreeSet::new();
    let mut index = 2usize;
    while index < args.len() {
        let option = args[index].as_str();
        if !matches!(option, "--templates" | "--max-bytes") {
            eprintln!("unknown hygienic-gen option `{option}`");
            return Err(2);
        }
        if !seen.insert(option.to_owned()) {
            eprintln!("duplicate hygienic-gen option `{option}`");
            return Err(2);
        }
        let value = args.get(index + 1).ok_or_else(|| {
            eprintln!("hygienic-gen option `{option}` requires a value");
            2
        })?;
        match option {
            "--templates" => templates = hygienic_templates(option, value)?,
            "--max-bytes" => max_bytes = property_number(option, value)?,
            _ => unreachable!("closed hygienic-gen option table"),
        }
        index += 2;
    }
    let selection = if templates.is_empty() {
        hygienic::Template::REGISTRY.to_vec()
    } else {
        templates
    };
    hygienic::HygienicGenOptions::new(&selection, max_bytes).map_err(|error| {
        eprintln!("{error}");
        2
    })
}

pub(super) fn hygienic_templates(option: &str, value: &str) -> Result<Vec<hygienic::Template>, u8> {
    let mut templates = Vec::new();
    for token in value.split(',') {
        let Some(template) = hygienic::Template::from_id(token) else {
            eprintln!(
                "hygienic-gen option `{option}` only accepts registry template ids; \
                 unknown `{token}`"
            );
            return Err(2);
        };
        if templates.contains(&template) {
            eprintln!("hygienic-gen option `{option}` repeats template `{token}`");
            return Err(2);
        }
        templates.push(template);
    }
    Ok(templates)
}

pub(super) fn abi_report_options(args: &[String]) -> Result<abi_report::AbiReportOptions, u8> {
    let mut functions: Vec<String> = Vec::new();
    let mut max_bytes = abi_report::AbiReportOptions::default().max_bytes;
    let mut seen = std::collections::BTreeSet::new();
    let mut index = 2usize;
    while index < args.len() {
        let option = args[index].as_str();
        match option {
            "--function" => {
                let value = args
                    .get(index + 1)
                    .filter(|value| !value.starts_with('-'))
                    .ok_or_else(|| {
                        eprintln!("abi-report option `{option}` requires a value");
                        2
                    })?;
                for token in value.split(',') {
                    if token.is_empty() {
                        eprintln!("abi-report option `{option}` requires nonempty selections");
                        return Err(2);
                    }
                    functions.push(token.to_owned());
                }
                index += 2;
            }
            "--max-bytes" => {
                if !seen.insert(option.to_owned()) {
                    eprintln!("duplicate abi-report option `{option}`");
                    return Err(2);
                }
                let value = args.get(index + 1).ok_or_else(|| {
                    eprintln!("abi-report option `{option}` requires a value");
                    2
                })?;
                max_bytes = property_number(option, value)?;
                index += 2;
            }
            other => {
                eprintln!("unknown abi-report option `{other}`");
                return Err(2);
            }
        }
    }
    abi_report::AbiReportOptions::new(functions, max_bytes).map_err(|error| {
        eprintln!("{error}");
        2
    })
}

pub(super) fn c_header_options(args: &[String]) -> Result<(c_header::CHeaderOptions, bool), u8> {
    let mut functions: Vec<String> = Vec::new();
    let mut max_bytes = c_header::CHeaderOptions::default().max_bytes;
    let mut emit_header = false;
    let mut seen = std::collections::BTreeSet::new();
    let mut index = 2usize;
    while index < args.len() {
        let option = args[index].as_str();
        match option {
            "--function" => {
                let value = args
                    .get(index + 1)
                    .filter(|value| !value.starts_with('-'))
                    .ok_or_else(|| {
                        eprintln!("c-header option `{option}` requires a value");
                        2
                    })?;
                for token in value.split(',') {
                    if token.is_empty() {
                        eprintln!("c-header option `{option}` requires nonempty selections");
                        return Err(2);
                    }
                    functions.push(token.to_owned());
                }
                index += 2;
            }
            "--max-bytes" => {
                if !seen.insert(option.to_owned()) {
                    eprintln!("duplicate c-header option `{option}`");
                    return Err(2);
                }
                let value = args.get(index + 1).ok_or_else(|| {
                    eprintln!("c-header option `{option}` requires a value");
                    2
                })?;
                max_bytes = property_number(option, value)?;
                index += 2;
            }
            "--emit-header" => {
                if !seen.insert(option.to_owned()) {
                    eprintln!("duplicate c-header option `{option}`");
                    return Err(2);
                }
                emit_header = true;
                index += 1;
            }
            other => {
                eprintln!("unknown c-header option `{other}`");
                return Err(2);
            }
        }
    }
    let options = c_header::CHeaderOptions::new(functions, max_bytes).map_err(|error| {
        eprintln!("{error}");
        2
    })?;
    Ok((options, emit_header))
}

pub(super) fn freestanding_object_options(
    args: &[String],
) -> Result<freestanding_object::FreestandingObjectOptions, u8> {
    let mut max_bytes = freestanding_object::FreestandingObjectOptions::default().max_bytes;
    let mut seen = std::collections::BTreeSet::new();
    let mut index = 2usize;
    while index < args.len() {
        let option = args[index].as_str();
        match option {
            "--max-bytes" => {
                if !seen.insert(option.to_owned()) {
                    eprintln!("duplicate freestanding-object option `{option}`");
                    return Err(2);
                }
                let value = args.get(index + 1).ok_or_else(|| {
                    eprintln!("freestanding-object option `{option}` requires a value");
                    2
                })?;
                max_bytes = property_number(option, value)?;
                index += 2;
            }
            other => {
                eprintln!("unknown freestanding-object option `{other}`");
                return Err(2);
            }
        }
    }
    freestanding_object::FreestandingObjectOptions::new(max_bytes).map_err(|error| {
        eprintln!("{error}");
        2
    })
}

pub(super) fn capability_manifest_options(
    args: &[String],
) -> Result<capability_manifest::CapabilityManifestOptions, u8> {
    let mut max_bytes = capability_manifest::CapabilityManifestOptions::default().max_bytes;
    let mut seen = std::collections::BTreeSet::new();
    let mut index = 2usize;
    while index < args.len() {
        let option = args[index].as_str();
        if !matches!(option, "--max-bytes") {
            eprintln!("unknown capability-manifest option `{option}`");
            return Err(2);
        }
        if !seen.insert(option.to_owned()) {
            eprintln!("duplicate capability-manifest option `{option}`");
            return Err(2);
        }
        let value = args.get(index + 1).ok_or_else(|| {
            eprintln!("capability-manifest option `{option}` requires a value");
            2
        })?;
        max_bytes = property_number(option, value)?;
        index += 2;
    }
    capability_manifest::CapabilityManifestOptions::new(max_bytes).map_err(|error| {
        eprintln!("{error}");
        2
    })
}

pub(super) fn package_report_options(
    args: &[String],
) -> Result<package_report::PackageReportOptions, u8> {
    let mut max_bytes = package_report::PackageReportOptions::default().max_bytes;
    let mut seen = std::collections::BTreeSet::new();
    let mut index = 2usize;
    while index < args.len() {
        let option = args[index].as_str();
        if !matches!(option, "--max-bytes") {
            eprintln!("unknown package-report option `{option}`");
            return Err(2);
        }
        if !seen.insert(option.to_owned()) {
            eprintln!("duplicate package-report option `{option}`");
            return Err(2);
        }
        let value = args.get(index + 1).ok_or_else(|| {
            eprintln!("package-report option `{option}` requires a value");
            2
        })?;
        max_bytes = property_number(option, value)?;
        index += 2;
    }
    package_report::PackageReportOptions::new(max_bytes).map_err(|error| {
        eprintln!("{error}");
        2
    })
}

pub(super) fn region_report_options(
    args: &[String],
) -> Result<region_report::RegionReportOptions, u8> {
    let mut max_bytes = region_report::RegionReportOptions::default().max_bytes;
    let mut seen = std::collections::BTreeSet::new();
    let mut index = 2usize;
    while index < args.len() {
        let option = args[index].as_str();
        if !matches!(option, "--max-bytes") {
            eprintln!("unknown region-report option `{option}`");
            return Err(2);
        }
        if !seen.insert(option.to_owned()) {
            eprintln!("duplicate region-report option `{option}`");
            return Err(2);
        }
        let value = args.get(index + 1).ok_or_else(|| {
            eprintln!("region-report option `{option}` requires a value");
            2
        })?;
        max_bytes = property_number(option, value)?;
        index += 2;
    }
    region_report::RegionReportOptions::new(max_bytes).map_err(|error| {
        eprintln!("{error}");
        2
    })
}

pub(super) fn assurance_manifest_options(
    args: &[String],
) -> Result<assurance_manifest::AssuranceManifestOptions, u8> {
    let defaults = assurance_manifest::AssuranceManifestOptions::default();
    let mut max_bytes = defaults.max_bytes;
    let mut max_obligations = defaults.max_obligations;
    let mut seen = std::collections::BTreeSet::new();
    let mut index = 2usize;
    while index < args.len() {
        let option = args[index].as_str();
        if !matches!(option, "--max-bytes" | "--max-obligations") {
            eprintln!("unknown assurance-manifest option `{option}`");
            return Err(2);
        }
        if !seen.insert(option.to_owned()) {
            eprintln!("duplicate assurance-manifest option `{option}`");
            return Err(2);
        }
        let value = args.get(index + 1).ok_or_else(|| {
            eprintln!("assurance-manifest option `{option}` requires a value");
            2
        })?;
        match option {
            "--max-bytes" => max_bytes = property_number(option, value)?,
            "--max-obligations" => max_obligations = property_number(option, value)?,
            _ => unreachable!(),
        }
        index += 2;
    }
    assurance_manifest::AssuranceManifestOptions::new(max_bytes, max_obligations).map_err(|error| {
        eprintln!("{error}");
        2
    })
}

pub(super) fn project_assurance_manifest_options(
    args: &[String],
) -> Result<assurance_manifest::project::ProjectAssuranceOptions, u8> {
    use semaprax::architecture_claims::{
        ArchitectureClaim, ArchitectureClaimSet, MAX_ARCHITECTURE_CLAIMS_PER_SET,
    };
    use semaprax::assurance_manifest::project::ProjectAssuranceOptions;

    let defaults = ProjectAssuranceOptions::default();
    let mut max_bytes = defaults.max_bytes;
    let mut max_obligations = defaults.max_obligations;
    let mut claims = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut index = 2usize;
    while index < args.len() {
        let option = args[index].as_str();
        match option {
            "--max-bytes" | "--max-obligations" => {
                if !seen.insert(option.to_owned()) {
                    eprintln!("duplicate project-assurance-manifest option `{option}`");
                    return Err(2);
                }
                let value = args.get(index + 1).ok_or_else(|| {
                    eprintln!("project-assurance-manifest option `{option}` requires a value");
                    2
                })?;
                match option {
                    "--max-bytes" => max_bytes = property_number(option, value)?,
                    "--max-obligations" => max_obligations = property_number(option, value)?,
                    _ => unreachable!(),
                }
                index += 2;
            }
            "--forbid-reaches" => {
                let claim_id = args.get(index + 1).ok_or_else(|| {
                    eprintln!(
                        "project-assurance-manifest option `--forbid-reaches` requires <claim-id> <from-id> <to-id>"
                    );
                    2
                })?;
                let from = args.get(index + 2).ok_or_else(|| {
                    eprintln!(
                        "project-assurance-manifest option `--forbid-reaches` requires <claim-id> <from-id> <to-id>"
                    );
                    2
                })?;
                let to = args.get(index + 3).ok_or_else(|| {
                    eprintln!(
                        "project-assurance-manifest option `--forbid-reaches` requires <claim-id> <from-id> <to-id>"
                    );
                    2
                })?;
                let claim = ArchitectureClaim::forbid_reaches(claim_id, from, to)
                    .map_err(|errors| report(&errors, false))?;
                // The claim-set constructor owns this diagnostic, but parsing
                // retains at most its one rejected overflow claim.
                if claims.len() >= MAX_ARCHITECTURE_CLAIMS_PER_SET {
                    claims.push(claim);
                    return ArchitectureClaimSet::new(claims)
                        .map(|_| unreachable!())
                        .map_err(|errors| report(&errors, false));
                }
                claims.push(claim);
                index += 4;
            }
            _ => {
                eprintln!("unknown project-assurance-manifest option `{option}`");
                return Err(2);
            }
        }
    }
    let options = ProjectAssuranceOptions::new(max_bytes, max_obligations).map_err(|error| {
        eprintln!("{error}");
        2
    })?;
    if claims.is_empty() {
        return Ok(options);
    }
    ArchitectureClaimSet::new(claims)
        .map(|claims| options.with_claims(claims))
        .map_err(|errors| report(&errors, false))
}

fn assurance_policy_profile(
    option: &str,
    value: &str,
) -> Result<assurance_policy::PolicyProfile, u8> {
    assurance_policy::PolicyProfile::from_token(value).ok_or_else(|| {
        eprintln!(
            "{option} must be one of `require-static`, `allow-runtime-guard`, \
             `allow-test-evidence`, `report-only`"
        );
        2
    })
}

pub(super) fn assurance_policy_options(
    args: &[String],
) -> Result<
    (
        assurance_manifest::AssuranceManifestOptions,
        assurance_policy::PolicyProfile,
    ),
    u8,
> {
    let defaults = assurance_manifest::AssuranceManifestOptions::default();
    let mut max_bytes = defaults.max_bytes;
    let mut max_obligations = defaults.max_obligations;
    let mut profile = None;
    let mut seen = std::collections::BTreeSet::new();
    let mut index = 2usize;
    while index < args.len() {
        let option = args[index].as_str();
        if !matches!(option, "--profile" | "--max-bytes" | "--max-obligations") {
            eprintln!("unknown assurance-policy option `{option}`");
            return Err(2);
        }
        if !seen.insert(option.to_owned()) {
            eprintln!("duplicate assurance-policy option `{option}`");
            return Err(2);
        }
        let value = args.get(index + 1).ok_or_else(|| {
            eprintln!("assurance-policy option `{option}` requires a value");
            2
        })?;
        match option {
            "--profile" => profile = Some(assurance_policy_profile(option, value)?),
            "--max-bytes" => max_bytes = property_number(option, value)?,
            "--max-obligations" => max_obligations = property_number(option, value)?,
            _ => unreachable!(),
        }
        index += 2;
    }
    let profile = profile.ok_or_else(|| {
        eprintln!("assurance-policy requires `--profile <name>`");
        2
    })?;
    let options = assurance_manifest::AssuranceManifestOptions::new(max_bytes, max_obligations)
        .map_err(|error| {
            eprintln!("{error}");
            2
        })?;
    Ok((options, profile))
}

pub(super) fn assurance_diff_options(
    args: &[String],
) -> Result<
    (
        assurance_manifest::AssuranceManifestOptions,
        assurance_policy::PolicyProfile,
        Option<String>,
        bool,
    ),
    u8,
> {
    let defaults = assurance_manifest::AssuranceManifestOptions::default();
    let mut max_bytes = defaults.max_bytes;
    let mut max_obligations = defaults.max_obligations;
    let mut profile = None;
    let mut as_of = None;
    let mut seen = std::collections::BTreeSet::new();
    let mut index = 3usize;
    while index < args.len() {
        let option = args[index].as_str();
        if !matches!(
            option,
            "--profile" | "--max-bytes" | "--max-obligations" | "--as-of" | "--strict"
        ) {
            eprintln!("unknown assurance-diff option `{option}`");
            return Err(2);
        }
        if !seen.insert(option.to_owned()) {
            eprintln!("duplicate assurance-diff option `{option}`");
            return Err(2);
        }
        if option == "--strict" {
            index += 1;
            continue;
        }
        let value = args.get(index + 1).ok_or_else(|| {
            eprintln!("assurance-diff option `{option}` requires a value");
            2
        })?;
        match option {
            "--profile" => profile = Some(assurance_policy_profile(option, value)?),
            "--max-bytes" => max_bytes = property_number(option, value)?,
            "--max-obligations" => max_obligations = property_number(option, value)?,
            "--as-of" => as_of = Some(value.clone()),
            _ => unreachable!(),
        }
        index += 2;
    }
    let profile = profile.ok_or_else(|| {
        eprintln!("assurance-diff requires `--profile <name>`");
        2
    })?;
    let options = assurance_manifest::AssuranceManifestOptions::new(max_bytes, max_obligations)
        .map_err(|error| {
            eprintln!("{error}");
            2
        })?;
    Ok((options, profile, as_of, seen.contains("--strict")))
}

pub(super) fn simd_report_options(args: &[String]) -> Result<simd_report::SimdReportOptions, u8> {
    let mut max_bytes = simd_report::SimdReportOptions::default().max_bytes;
    let mut seen = std::collections::BTreeSet::new();
    let mut index = 2usize;
    while index < args.len() {
        let option = args[index].as_str();
        if !matches!(option, "--max-bytes") {
            eprintln!("unknown simd-report option `{option}`");
            return Err(2);
        }
        if !seen.insert(option.to_owned()) {
            eprintln!("duplicate simd-report option `{option}`");
            return Err(2);
        }
        let value = args.get(index + 1).ok_or_else(|| {
            eprintln!("simd-report option `{option}` requires a value");
            2
        })?;
        max_bytes = property_number(option, value)?;
        index += 2;
    }
    simd_report::SimdReportOptions::new(max_bytes).map_err(|error| {
        eprintln!("{error}");
        2
    })
}

pub(super) fn protocol_check_options(
    args: &[String],
) -> Result<protocol_check::ProtocolCheckOptions, u8> {
    let mut max_bytes = protocol_check::ProtocolCheckOptions::default().max_bytes;
    let mut seen = std::collections::BTreeSet::new();
    let mut index = 2usize;
    while index < args.len() {
        let option = args[index].as_str();
        if !matches!(option, "--max-bytes") {
            eprintln!("unknown protocol-check option `{option}`");
            return Err(2);
        }
        if !seen.insert(option.to_owned()) {
            eprintln!("duplicate protocol-check option `{option}`");
            return Err(2);
        }
        let value = args.get(index + 1).ok_or_else(|| {
            eprintln!("protocol-check option `{option}` requires a value");
            2
        })?;
        max_bytes = property_number(option, value)?;
        index += 2;
    }
    protocol_check::ProtocolCheckOptions::new(max_bytes).map_err(|error| {
        eprintln!("{error}");
        2
    })
}

#[cfg(test)]
#[path = "report_options/tests.rs"]
mod tests;
