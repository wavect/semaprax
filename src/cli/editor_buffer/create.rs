//! Fresh standalone modules only. Drafts have no authority over existing IDs.
use semaprax::ast::Program;
use semaprax::diagnostic::Diagnostic;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io::Write as _;
use std::ops::Range;

pub(super) const MAX_INPUT: u64 = 64 * 1024;
const MAX_MEMBERS: usize = 16;
const SEPARATOR: &str = "\n---\n";
const MAX_OUTPUT: usize = 1024 * 1024;

fn word(name: &str) -> bool {
    (1..=63).contains(&name.len())
        && !name.as_bytes()[0].is_ascii_digit()
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn path(name: &str) -> bool {
    name.split('.').take(5).count() <= 4 && name.split('.').all(word)
}

// Exclude comments and quoted literals before counting delimiters. This is
// just a resource limit. The real parser owns declaration and body boundaries.
fn bounded(body: &str) -> bool {
    if ["//", "/*", "*/"]
        .iter()
        .any(|marker| body.contains(marker))
    {
        return false;
    }
    let mut depth = 0u32;
    for byte in body.bytes() {
        match byte {
            b'{' | b'(' | b'[' if depth < 64 => depth += 1,
            b'}' | b')' | b']' if depth > 0 => depth -= 1,
            b'{' | b'(' | b'[' | b'}' | b')' | b']' | b'@' | b'"' | b'\'' => return false,
            b' '..=b'~' | b'\n' => {}
            _ => return false,
        }
    }
    depth == 0
}

fn standalone(program: &Program, module: &str) -> bool {
    program.module == module
        && program.module_uses.is_empty()
        && program.permits.is_empty()
        && program.types.is_empty()
        && program.interfaces.is_empty()
        && program.protocols.is_empty()
        && program.implementations.is_empty()
        && program.session_protocols.is_empty()
        && program.agents.is_empty()
        && (1..=64).contains(&program.functions.len())
        && program.functions.iter().all(|f| {
            f.type_parameters.is_empty()
                && f.effects.is_empty()
                && f.follows.is_none()
                && f.yields.is_none()
        })
}

pub(super) fn canonical(input: &str, budget: usize) -> Option<String> {
    compile(input, budget).ok()
}

enum Problem {
    Profile,
    Entry,
    Limit,
    Compiler(Box<Diagnostic>, Option<Range<usize>>),
}

// Only map a span lying wholly in copied text. Coordinates in a generated
// wrapper, identity line or across a splice have no source range.
impl Problem {
    fn diagnostic(
        d: Diagnostic,
        inserted: &[Range<usize>],
        raw_body: usize,
        input_body: usize,
    ) -> Self {
        let span = d.span.and_then(|s| {
            let mut shift = 0;
            if s.start >= s.end {
                return None;
            }
            for extra in inserted {
                if extra.start >= s.end {
                    break;
                }
                if extra.end > s.start {
                    return None;
                }
                shift += extra.len();
            }
            let start = s.start.checked_sub(shift + raw_body)? + input_body;
            Some(start..start + (s.end - s.start))
        });
        Self::Compiler(Box::new(d), span)
    }

    fn row(self, member: usize, base: usize) -> serde_json::Value {
        match self {
            Self::Compiler(d, span) => json!({
                "member":member, "code":d.code,
                "range":span.map(|s| [base+s.start,base+s.end]),
                "message":d.message, "help":d.help
            }),
            other => json!({"member":member,"reason": match other {
                Self::Entry => "expected a final return expression",
                Self::Limit => "canonical output exceeds byte limit",
                _ => "outside standalone creation profile"
            }}),
        }
    }
}

fn compile(input: &str, budget: usize) -> Result<String, Problem> {
    let (header, body) = input.split_once('\n').ok_or(Problem::Profile)?;
    let (module, prefix) = header.split_once(' ').ok_or(Problem::Profile)?;
    if !path(module) || !path(prefix) || prefix.split('.').next() == Some("core") || !bounded(body)
    {
        return Err(Problem::Profile);
    }
    let raw = format!("module {module};\n{body}");
    let raw_body = raw.len() - body.len();
    let input_body = header.len() + 1;
    let parsed = semaprax::parse(&raw, super::LABEL)
        .map_err(|d| Problem::diagnostic(d, &[], raw_body, input_body))?;
    let mut inserted = Vec::new();
    if !standalone(&parsed, module) {
        return Err(Problem::Profile);
    }
    let mut names = BTreeSet::new();
    let mut expanded = String::new();
    let mut from = 0;
    for function in &parsed.functions {
        let start = function.span.start;
        // `main` without `@id` already carries its default identity.
        let default = function.name == "main" && function.stable_id == format!("{module}.main");
        if function.explicit_id && !default
            || !word(&function.name)
            || !names.insert(&function.name)
            || !raw.get(..start).ok_or(Problem::Profile)?.ends_with('\n')
            || !raw.get(start..).ok_or(Problem::Profile)?.starts_with("fn ")
        {
            return Err(Problem::Profile);
        }
        expanded.push_str(raw.get(from..start).ok_or(Problem::Profile)?);
        let offset = expanded.len();
        writeln!(expanded, "@id(\"{prefix}.{}\")", function.name).map_err(|_| Problem::Profile)?;
        inserted.push(offset..expanded.len());
        from = start;
    }
    expanded.push_str(raw.get(from..).ok_or(Problem::Profile)?);
    let checked = semaprax::check(&expanded, super::LABEL).map_err(|errors| {
        errors
            .into_iter()
            .find(|d| d.severity.is_error())
            .map_or(Problem::Profile, |d| {
                Problem::diagnostic(d, &inserted, raw_body, input_body)
            })
    })?;
    let text = semaprax::format::canonical(&checked);
    if text.len() > budget.min(MAX_OUTPUT) {
        return Err(Problem::Limit);
    }
    // Recheck the exact bytes that will leave the process. A change to the
    // formatter must never drop an ID, insert a declaration or alter its owner.
    let output = semaprax::check(&text, super::LABEL).map_err(|_| Problem::Profile)?;
    if !standalone(&output, module)
        || output.functions.len() != parsed.functions.len()
        || !output
            .functions
            .iter()
            .zip(&parsed.functions)
            .all(|(f, original)| {
                f.explicit_id
                    && f.name == original.name
                    && f.stable_id == format!("{prefix}.{}", f.name)
            })
        || semaprax::format::canonical(&output) != text
    {
        return Err(Problem::Profile);
    }
    Ok(text)
}

// The last line names the entry expression. Bound the two regions separately
// so neither can close a delimiter belonging to the other or to the wrapper.
fn sketch(input: &str) -> Result<String, Problem> {
    let source = input.strip_suffix('\n').unwrap_or(input);
    let (preamble, last) = source.rsplit_once('\n').ok_or(Problem::Entry)?;
    let expression = last.strip_prefix("return ").ok_or(Problem::Entry)?;
    if expression.trim().is_empty() || expression.contains(';') || !bounded(expression) {
        return Err(Problem::Entry);
    }
    if !bounded(preamble) {
        return Err(Problem::Profile);
    }
    let expanded = format!("{preamble}\nfn main()->i64{{{expression}}}\n");
    compile(&expanded, MAX_OUTPUT).map_err(|problem| match problem {
        Problem::Compiler(d, span) => {
            let original = span.and_then(|s| {
                if s.end <= preamble.len() {
                    return Some(s);
                }
                let offset = preamble.len() + 1 + "fn main()->i64{".len();
                if s.start < offset || s.end > offset + expression.len() {
                    return None;
                }
                let target = preamble.len() + 1 + "return ".len();
                Some(target + (s.start - offset)..target + (s.end - offset))
            });
            Problem::Compiler(d, original)
        }
        other => other,
    })
}

// The input is already bounded by MAX_INPUT. Stage everything privately.
// Check-only mode charges the same byte budget and skips only publication.
pub(super) fn sketches(input: &str, operation: &str) -> Result<String, usize> {
    let (output, count) = checked_batch(input, operation != "sketch")?;
    if operation == "sketch-check" {
        return Ok(format!("ok {count}\n"));
    }
    Ok(output)
}

fn checked_batch(input: &str, batch: bool) -> Result<(String, usize), usize> {
    let mut count = 0;
    let mut output = String::new();
    for (i, member) in input.split(SEPARATOR).enumerate() {
        count = i + 1;
        if count > MAX_MEMBERS || (!batch && count > 1) {
            return Err(count);
        }
        let text = sketch(member).map_err(|_| count)?;
        if output.len() + wire_len(&text, batch) > MAX_OUTPUT {
            return Err(count);
        }
        if batch {
            writeln!(output, "{}", text.len()).map_err(|_| count)?;
        }
        output.push_str(&text);
    }
    Ok((output, count))
}

fn wire_len(text: &str, batch: bool) -> usize {
    text.len()
        + if batch {
            text.len().to_string().len() + 1
        } else {
            0
        }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Review {
    Full,
    Brief,
    Compact,
    Edits,
}

// A suggestion is only a candidate. Require a plain call to a misspelled
// identifier, a matching local declaration and a complete batch recheck.
// Never interpret arbitrary help text as source or edit a generated name.
fn replacement(input: &str, problem: &Problem) -> Option<(Range<usize>, String)> {
    let Problem::Compiler(error, Some(range)) = problem else {
        return None;
    };
    if error.code != "SPX-T203" {
        return None;
    }
    let call = input.get(range.clone())?;
    let (left, _) = call.split_once('(')?;
    let old = left.trim_end();
    if !word(old) || !call.ends_with(')') || error.message != format!("unknown function `{old}`") {
        return None;
    }
    let new = error
        .help
        .as_deref()?
        .strip_prefix("did you mean `")?
        .strip_suffix("`?")?;
    if !word(new) || new == old || new == "main" {
        return None;
    }
    let (header, body) = input
        .trim_end_matches('\n')
        .rsplit_once('\n')?
        .0
        .split_once('\n')?;
    let module = header.split_once(' ')?.0;
    let helpers = semaprax::parse(&format!("module {module};\n{body}\n"), super::LABEL).ok()?;
    if !helpers.functions.iter().any(|f| f.name == new) {
        return None;
    }
    Some((range.start..range.start + old.len(), new.to_owned()))
}

fn plan(
    source: &str,
    edits: &[(usize, Range<usize>, String)],
    failures: usize,
) -> Result<String, u8> {
    let refuse = || {
        eprintln!("editor-buffer sketch-review cannot verify a complete repair");
        1u8
    };
    if edits.len() != failures {
        return Err(refuse());
    }
    let mut candidate = source.to_owned();
    for (_, range, name) in edits.iter().rev() {
        candidate.replace_range(range.clone(), name);
    }
    if !edits.is_empty()
        && (candidate.len() > MAX_INPUT as usize || sketches(&candidate, "sketch-check").is_err())
    {
        return Err(refuse());
    }
    Ok(candidate)
}

pub(super) struct Proposal {
    pub digest: String,
    pub candidate: Option<String>,
    pub report: serde_json::Value,
    pub work: BatchWork,
}

/// A length is retained only after the standalone member's full checks.
/// Entry order is the split order in the corresponding immutable source.
#[derive(Clone, Default)]
pub(super) struct BatchWork {
    costs: Vec<Option<usize>>,
    reused: usize,
}

impl BatchWork {
    pub fn counts(&self) -> (usize, usize) {
        (self.costs.len() - self.reused, self.reused)
    }

    pub fn check(&self, original: &str, candidate: &str, incremental: bool) -> Result<Self, usize> {
        let mut next = Self::default();
        let mut total = 0;
        for (i, input) in candidate.split(SEPARATOR).enumerate() {
            if i >= MAX_MEMBERS {
                return Err(i + 1);
            }
            // Members cannot import one another. Keep the key byte-exact,
            // even for whitespace changes. Never look outside this generation.
            let cached = if incremental {
                original
                    .split(SEPARATOR)
                    .zip(&self.costs)
                    .find_map(|(old, cost)| if old == input { *cost } else { None })
            } else {
                None
            };
            let cost = match cached {
                Some(length) => {
                    next.reused += 1;
                    length
                }
                None => wire_len(&sketch(input).map_err(|_| i + 1)?, true),
            };
            total += cost;
            if total > MAX_OUTPUT {
                return Err(i + 1);
            }
            next.costs.push(Some(cost));
        }
        Ok(next)
    }
}

struct Findings {
    work: BatchWork,
    members: usize,
    failures: Vec<serde_json::Value>,
    edits: Vec<(usize, Range<usize>, String)>,
}

fn digest(source: &str) -> String {
    format!(
        "{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(source.as_bytes()))
    )
}

impl Findings {
    fn propose(&self, source: &str) -> Result<Proposal, u8> {
        let candidate = plan(source, &self.edits, self.failures.len())?;
        let rows: Vec<_> = self
            .edits
            .iter()
            .map(|(n, r, name)| json!([n, r.start, r.end, name]))
            .collect();
        let digest = digest(source);
        Ok(Proposal {
            report: json!(["se1", digest, self.members, rows]),
            work: self.work.clone(),
            digest,
            candidate: (!rows.is_empty()).then_some(candidate),
        })
    }
}

pub(super) fn proposal(source: &str) -> Result<Proposal, u8> {
    inspect(source, Review::Edits)?.propose(source)
}

fn compact(row: &serde_json::Value) -> serde_json::Value {
    if let Some(reason) = row.get("reason") {
        return json!([row["member"], reason]);
    }
    let advice = row
        .get("help")
        .filter(|h| !h.is_null())
        .unwrap_or(&row["message"]);
    json!([
        row["member"],
        row["range"][0],
        row["range"][1],
        row["code"],
        advice
    ])
}

fn inspect(source: &str, mode: Review) -> Result<Findings, u8> {
    let mut edits = Vec::new();
    let members = source.split(SEPARATOR).count();
    if members > MAX_MEMBERS {
        eprintln!("editor-buffer sketch-review exceeds member limit");
        return Err(1);
    }
    let mut failures = Vec::new();
    let mut base = 0;
    let mut staged = 0;
    let mut work = BatchWork::default();
    for (i, input) in source.split(SEPARATOR).enumerate() {
        let problem = match sketch(input) {
            Ok(text) => {
                let cost = wire_len(&text, true);
                staged += cost;
                if staged <= MAX_OUTPUT {
                    work.costs.push(Some(cost));
                }
                (staged > MAX_OUTPUT).then_some(Problem::Limit)
            }
            Err(problem) => Some(problem),
        };
        if let Some(problem) = problem {
            work.costs.push(None);
            if mode == Review::Edits {
                if let Some((r, name)) = replacement(input, &problem) {
                    edits.push((i + 1, base + r.start..base + r.end, name));
                }
            }
            failures.push(problem.row(i + 1, base));
        }
        base += input.len() + SEPARATOR.len();
    }
    Ok(Findings {
        work,
        members,
        failures,
        edits,
    })
}

// A report never changes the validation status of the submitted bytes.
pub(super) fn review(source: &str, budget: usize, mode: Review) -> Result<(), u8> {
    let findings = inspect(source, mode)?;
    let members = findings.members;
    let failures = &findings.failures;
    let bytes = if mode == Review::Brief {
        concise(members, failures).into_bytes()
    } else {
        let report = match mode {
            Review::Full => super::envelope(
                "sketch-review",
                &format!("sha256:{}", digest(source)),
                json!({"members":members,"failures":failures}),
            ),
            Review::Compact => json!([
                "sr1",
                digest(source),
                members,
                failures.iter().map(compact).collect::<Vec<_>>()
            ]),
            Review::Edits => findings.propose(source)?.report,
            Review::Brief => unreachable!(),
        };
        let mut bytes = serde_json::to_vec(&report).map_err(|_| 1u8)?;
        bytes.push(b'\n');
        bytes
    };
    if bytes.len() > budget {
        eprintln!("editor-buffer sketch-review exceeds byte limit");
        return Err(1);
    }
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(&bytes)
        .and_then(|_| stdout.flush())
        .map_err(|_| 1u8)?;
    if failures.is_empty() {
        Ok(())
    } else {
        Err(1)
    }
}

fn concise(members: usize, failures: &[serde_json::Value]) -> String {
    if failures.is_empty() {
        return format!("ok {members}\n");
    }
    let mut output = String::new();
    for row in failures {
        let _ = write!(output, "{}", row["member"]);
        if let Some(range) = row["range"].as_array() {
            let _ = write!(output, "@{}..{}", range[0], range[1]);
        }
        if let Some(code) = row["code"].as_str() {
            let _ = write!(output, " {code}");
        }
        // A brief answer gives the first actionable hint, falling back to
        // the compiler message. Keep each member on exactly one line.
        let advice = row["help"]
            .as_str()
            .or_else(|| row["message"].as_str())
            .or_else(|| row["reason"].as_str())
            .unwrap_or("rejected");
        output.push(' ');
        output.extend(
            advice
                .chars()
                .map(|ch| if ch.is_control() { ' ' } else { ch }),
        );
        output.push('\n');
    }
    output
}
