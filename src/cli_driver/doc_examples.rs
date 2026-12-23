//! Guide examples are complete, isolated source modules. Only a returns
//! marker and an explicit caller flag together authorize pure evaluation.
use semaprax::audit_capsule::sha256_digest;
use semaprax::embedding_api::{
    execute_entry_source, ExecutionCancellation, ExecutionCapability, ExecutionOptions,
    ExecutionOutcome,
};
use semaprax::{format, parse};
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::io::Read as _;
use std::path::Path;

const MAX_DOCUMENT: usize = 1 << 20;
const MAX_SOURCE: usize = 64 << 10;
const MAX_EXAMPLES: usize = 64;
const MAX_STEPS: usize = 100_000;
const USAGE: &str = "expected semaprax check <file.md> --examples [--run] [--json]";

#[derive(Clone, Copy)]
enum Expect<'a> {
    Check,
    Diagnostic(&'a str),
    Returns(i64),
}

struct Block<'a> {
    line: usize,
    source: &'a str,
    expected: Expect<'a>,
}

fn marker(line: &str) -> Result<Option<Expect<'_>>, &'static str> {
    let Some(comment) = line.trim().strip_prefix("<!--") else {
        return Ok(None);
    };
    let lower = comment.trim_start().to_ascii_lowercase();
    if !lower.starts_with("expect") && !lower.starts_with("return") {
        return Ok(None);
    }
    if let Some(content) = line
        .strip_prefix("<!-- ")
        .and_then(|s| s.strip_suffix(" -->"))
    {
        if let Some(code) = content.strip_prefix("expect: ") {
            if let Some(suffix) = code.strip_prefix("SPX-") {
                if (2..=60).contains(&suffix.len())
                    && suffix.as_bytes()[0].is_ascii_uppercase()
                    && suffix
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')
                    && suffix.bytes().any(|b| b.is_ascii_digit())
                {
                    return Ok(Some(Expect::Diagnostic(code)));
                }
            }
        }
        if let Some(text) = content.strip_prefix("returns: ") {
            if let Ok(value) = text.parse::<i64>() {
                if value.to_string() == text {
                    return Ok(Some(Expect::Returns(value)));
                }
            }
        }
    }
    Err("malformed example marker")
}

fn fence(line: &str) -> Option<(&str, &str)> {
    let text = line.trim_start();
    let first = *text.as_bytes().first()?;
    if !matches!(first, b'`' | b'~') {
        return None;
    }
    let width = text.bytes().take_while(|&b| b == first).count();
    (width >= 3).then(|| text.split_at(width))
}

// Validate the entire fence and marker inventory before any example runs.
// Longer or foreign-language fences are opaque, including nested examples.
fn extract(document: &str) -> Result<Vec<Block<'_>>, String> {
    let mut blocks = Vec::new();
    let mut pending = None;
    let mut open: Option<(&str, usize, usize, Option<Expect<'_>>)> = None;
    let mut end = 0;
    for (index, raw) in document.split_inclusive('\n').enumerate() {
        let line_no = index + 1;
        let start = end;
        end += raw.len();
        let line = raw
            .strip_suffix("\r\n")
            .or_else(|| raw.strip_suffix('\n'))
            .unwrap_or(raw);
        if line.contains(['\r', '\0']) {
            return Err(format!("invalid text at line {line_no}"));
        }
        if let Some((delimiter, line, offset, expected)) = open {
            if let Some((closing, info)) = fence(raw) {
                if closing.starts_with(delimiter) && info.trim().is_empty() {
                    if let Some(expected) = expected {
                        let source = &document[offset..start];
                        if source.trim().is_empty() || source.len() > MAX_SOURCE {
                            return Err(format!("invalid example size at line {line}"));
                        }
                        blocks.push(Block {
                            line,
                            source,
                            expected,
                        });
                    }
                    open = None;
                }
            }
            continue;
        }
        if let Some((delimiter, info)) = fence(line) {
            let expected = if line == "```semaprax" {
                if blocks.len() >= MAX_EXAMPLES {
                    return Err("too many examples".to_owned());
                }
                Some(pending.take().unwrap_or(Expect::Check))
            } else {
                if info
                    .trim_start()
                    .to_ascii_lowercase()
                    .starts_with("semaprax")
                {
                    return Err(format!("invalid semaprax fence at line {line_no}"));
                }
                if pending.is_some() {
                    return Err(format!("misplaced example marker before line {line_no}"));
                }
                None
            };
            open = Some((delimiter, line_no, end, expected));
        } else if let Some(expected) = marker(line).map_err(|e| format!("{e} at line {line_no}"))? {
            if pending.replace(expected).is_some() {
                return Err(format!("duplicate example marker at line {line_no}"));
            }
        } else if pending.is_some() && !line.trim().is_empty() {
            return Err(format!("misplaced example marker before line {line_no}"));
        }
    }
    if let Some((_, line, _, _)) = open {
        return Err(format!("unclosed fence at line {line}"));
    }
    if pending.is_some() {
        return Err("unbound example marker".to_owned());
    }
    if blocks.is_empty() {
        return Err("no semaprax examples".to_owned());
    }
    Ok(blocks)
}

fn evaluate(source: &str, name: &str, expected: i64) -> (Value, &'static str) {
    let options = ExecutionOptions::new(MAX_STEPS).expect("fixed example fuel is valid");
    let report = execute_entry_source(
        &ExecutionCapability::grant("check --examples --run with a returns marker"),
        name,
        source,
        &options,
        &ExecutionCancellation::new(),
    );
    let steps = report.steps_used;
    let actual = match report.outcome {
        Some(ExecutionOutcome::ReturnedI64(value)) => {
            let result = if value == expected {
                "passed"
            } else {
                "failed"
            };
            return (
                json!({"kind":"returned","value":value.to_string(),"steps":steps}),
                result,
            );
        }
        Some(ExecutionOutcome::LanguageFailure { status_json }) => {
            let status: Value =
                serde_json::from_str(&status_json).expect("normalized interpreter status");
            json!({"kind":"language_failure","status":status,"steps":steps})
        }
        Some(ExecutionOutcome::CallDepthExceeded) => {
            json!({"kind":"call_depth_exceeded","steps":steps})
        }
        Some(ExecutionOutcome::FuelExhausted) => json!({"kind":"fuel_exhausted","steps":steps}),
        Some(ExecutionOutcome::Cancelled { before_step }) => {
            json!({"kind":"cancelled","before_step":before_step,"steps":steps})
        }
        None => json!({"kind":"refused","code":report.diagnostics.first().map(|d| d.code)}),
    };
    (actual, "failed")
}

fn check(block: &Block<'_>, run: bool) -> (Value, &'static str) {
    let name = format!("guide-line-{}.spx", block.line);
    let source = block.source.replace("\r\n", "\n");
    let parsed = parse(&source, &name);
    let diagnostics = match &parsed {
        Ok(program) => semaprax::verify::analyze(program).diagnostics,
        Err(error) => vec![error.clone()],
    };
    let errors: Vec<_> = diagnostics
        .iter()
        .filter(|d| d.severity.is_error())
        .collect();
    let expected_error = matches!(block.expected, Expect::Diagnostic(_));
    if !errors.is_empty() || (!expected_error && !diagnostics.is_empty()) {
        let matched = matches!(block.expected, Expect::Diagnostic(code)
            if !errors.is_empty() && errors.iter().all(|d| d.code == code));
        let first = errors.first().copied().unwrap_or(&diagnostics[0]);
        let codes: Vec<_> = diagnostics
            .iter()
            .filter(|d| errors.is_empty() || d.severity.is_error())
            .take(16)
            .map(|d| d.code)
            .collect();
        let count = if errors.is_empty() {
            diagnostics.len()
        } else {
            errors.len()
        };
        return (
            json!({"kind":"diagnostic","codes":codes,"count":count,
                    "line":first.span.map(|span| block.line + span.line),
                    "column":first.span.map(|span| span.column)}),
            if matched { "passed" } else { "failed" },
        );
    }
    if expected_error {
        return (json!({"kind":"unexpected_success"}), "failed");
    }
    let program = parsed.expect("parse error handled above");
    if format::canonical(&program) != source {
        return (json!({"kind":"noncanonical"}), "failed");
    }
    if let Expect::Returns(value) = block.expected {
        if !run {
            return (json!({"kind":"deferred"}), "deferred");
        }
        if !program.permits.is_empty()
            || !program.module_uses.is_empty()
            || program
                .functions
                .iter()
                .any(|f| !f.effects.is_empty() || f.yields.is_some())
        {
            return (json!({"kind":"unsupported_effects"}), "failed");
        }
        return evaluate(&source, &name, value);
    }
    (json!({"kind":"checked"}), "passed")
}

fn report(document: &str, run: bool) -> Result<Value, String> {
    let blocks = extract(document)?;
    let mut examples = Vec::new();
    let mut passed = 0;
    let mut deferred = 0;
    for (index, block) in blocks.iter().enumerate() {
        let expected = match block.expected {
            Expect::Check => json!({"kind":"check"}),
            Expect::Diagnostic(code) => json!({"kind":"diagnostic","code":code}),
            Expect::Returns(value) => json!({"kind":"returns","value":value.to_string()}),
        };
        let (actual, result) = check(block, run);
        passed += usize::from(result == "passed");
        deferred += usize::from(result == "deferred");
        examples.push(json!({"ordinal":index+1,"line":block.line,"source":sha256_digest(block.source.as_bytes()),
            "expected":expected,"actual":actual,"result":result}));
    }
    let total = examples.len();
    Ok(
        json!({"schema":"semaprax.doc-examples.v1","guide":sha256_digest(document.as_bytes()),
              "run":run,"total":total,"passed":passed,"failed":total-passed-deferred,"deferred":deferred,
              "examples":examples}),
    )
}

fn describe(observation: &Value) -> String {
    let kind = observation["kind"].as_str().unwrap();
    if let Some(value) = observation["value"]
        .as_str()
        .or_else(|| observation["code"].as_str())
    {
        return format!("{kind} {value}");
    }
    if let Some(codes) = observation["codes"].as_array() {
        return format!(
            "{kind} {}",
            codes
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    if let Some(domain) = observation["status"]["domain_id"].as_str() {
        return format!("{kind} {domain}/{}", observation["status"]["code"]);
    }
    kind.to_owned()
}

fn human(report: &Value) -> String {
    let mut out = String::new();
    for row in report["examples"].as_array().unwrap() {
        writeln!(
            out,
            "#{} line {} {} expected {} observed {}",
            row["ordinal"],
            row["line"],
            row["result"].as_str().unwrap(),
            describe(&row["expected"]),
            describe(&row["actual"])
        )
        .unwrap();
    }
    writeln!(
        out,
        "{} examples, {} passed, {} failed, {} deferred",
        report["total"], report["passed"], report["failed"], report["deferred"]
    )
    .unwrap();
    out
}

pub(super) fn selected(args: &[String]) -> bool {
    args.get(2).is_some_and(|s| s == "--examples")
}

pub(super) fn run(args: &[String]) -> Result<(), u8> {
    let path = Path::new(&args[1]);
    let tail = &args[3..];
    let run = tail.first().is_some_and(|a| a == "--run");
    let json = tail.last().is_some_and(|a| a == "--json");
    if tail.len() != usize::from(run) + usize::from(json)
        || args[1].starts_with('-')
        || path.extension().and_then(|ext| ext.to_str()) != Some("md")
        || !path.is_file()
    {
        eprintln!("{USAGE}");
        return Err(2);
    }
    let mut document = String::new();
    let read = std::fs::File::open(path).and_then(|file| {
        file.take(MAX_DOCUMENT as u64 + 1)
            .read_to_string(&mut document)
    });
    if read.is_err() || document.len() > MAX_DOCUMENT {
        eprintln!("expected a UTF-8 guide of at most 1 MiB");
        return Err(2);
    }
    let result = report(&document, run).map_err(|reason| {
        eprintln!("example check refused at {reason}");
        2u8
    })?;
    if json {
        println!("{result}");
    } else {
        print!("{}", human(&result));
    }
    if result["passed"] == result["total"] {
        Ok(())
    } else {
        Err(1)
    }
}
