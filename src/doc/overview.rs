//! One byte-budgeted entry view of a module or Project: modules, signatures,
//! effects and contracts. Detail is dropped for the whole view, one class at a
//! time in [`DROPPED`] order, and the last line names what is missing.

use super::{Document, Entry};
use crate::diagnostic::{terminal_field, Diagnostic};
use crate::project::ProjectRevision;
use std::fmt::Write as _;

/// Detail classes in the order a small budget drops them.
pub const DROPPED: [&str; 6] = [
    "descriptions",
    "contracts",
    "members",
    "effects",
    "signatures",
    "declarations",
];

struct Module<'a> {
    path: &'a str,
    role: &'static str,
    document: Document,
}

/// Overview of one checked source file.
pub fn file(path: &str, document: Document, max_bytes: usize) -> Result<String, Vec<Diagnostic>> {
    let header = format!("revision {}\n", document.revision);
    let modules = [Module {
        path,
        role: "",
        document,
    }];
    fit(&header, &modules, max_bytes)
}

/// Overview of a retained Project, or of one declared source path.
pub fn project(
    revision: &ProjectRevision,
    selected: Option<&str>,
    max_bytes: usize,
) -> Result<String, Vec<Diagnostic>> {
    revision.check()?;
    let manifest = revision.manifest();
    let mut header = format!(
        "project {}\nrevision {}\n",
        terminal_field(manifest.name()),
        revision.project_revision()
    );
    let mut modules = Vec::new();
    for source in revision.sources() {
        if selected.is_some_and(|path| path != source.path()) {
            continue;
        }
        if source.source_graph_schema() == "semaprax.native-law.v1" {
            writeln!(header, "laws {}", terminal_field(source.path())).unwrap();
            continue;
        }
        let (program, comments) = super::project::checked_source(source)?;
        let document = super::document(&program, &comments);
        let role = if document.module == manifest.entry() {
            " (entry)"
        } else if document.module == manifest.test_module() {
            " (tests)"
        } else {
            ""
        };
        modules.push(Module {
            path: source.path(),
            role,
            document,
        });
    }
    if modules.is_empty() {
        return Err(vec![Diagnostic::io(
            "SPX-V213",
            "documentation module must be a declared Project source path",
        )]);
    }
    fit(&header, &modules, max_bytes)
}

fn fit(header: &str, modules: &[Module], max_bytes: usize) -> Result<String, Vec<Diagnostic>> {
    let complete = render(header, modules, 0);
    if complete.len() <= max_bytes {
        return Ok(complete);
    }
    let mut smallest = 0;
    for dropped in 1..=DROPPED.len() {
        let mut output = render(header, modules, dropped);
        writeln!(
            output,
            "omitted: {}; the complete overview needs --max-bytes {}",
            DROPPED[..dropped].join(", "),
            complete.len()
        )
        .unwrap();
        if output.len() <= max_bytes {
            return Ok(output);
        }
        smallest = output.len();
    }
    Err(vec![Diagnostic::io(
        "SPX-V213",
        format!("the smallest overview needs --max-bytes {smallest}"),
    )])
}

/// `dropped` counts the leading [`DROPPED`] classes this rendering leaves out.
fn render(header: &str, modules: &[Module], dropped: usize) -> String {
    let mut output = header.to_owned();
    for module in modules {
        let document = &module.document;
        write!(
            output,
            "\nmodule {} {}{}",
            terminal_field(&document.module),
            terminal_field(module.path),
            module.role
        )
        .unwrap();
        if dropped < 4 && !document.permits.is_empty() {
            write!(output, " permits {{ {} }}", document.permits.join(", ")).unwrap();
        }
        if dropped == DROPPED.len() {
            writeln!(output, ": {} declarations", document.entries.len()).unwrap();
            continue;
        }
        output.push('\n');
        for entry in &document.entries {
            render_entry(&mut output, entry, dropped);
        }
    }
    output
}

fn render_entry(output: &mut String, entry: &Entry, dropped: usize) {
    if dropped < 1 {
        for line in &entry.description {
            writeln!(output, "  // {}", terminal_field(line)).unwrap();
        }
    }
    write!(output, "  {}: ", terminal_field(&entry.id)).unwrap();
    if dropped >= 5 {
        writeln!(output, "{} {}", entry.kind, terminal_field(&entry.name)).unwrap();
        return;
    }
    // The canonical header line; members, effects and contracts follow it.
    let header = entry
        .signature
        .lines()
        .find(|line| !line.trim_start().starts_with("@id("))
        .unwrap_or_default();
    let header = header.trim_end_matches([' ', '{', '}', ';']);
    write!(output, "{}", terminal_field(header)).unwrap();
    if dropped < 3 {
        // A case already spells its fields.
        let members: Vec<_> = entry
            .members
            .iter()
            .filter(|member| member.kind != "case_field")
            .map(|member| member.text.trim_end_matches(';'))
            .collect();
        if !members.is_empty() {
            write!(output, " {{ {} }}", terminal_field(&members.join("; "))).unwrap();
        }
    }
    let values = |label| {
        entry
            .facts
            .iter()
            .filter(move |fact| fact.label == label)
            .flat_map(|fact| &fact.values)
    };
    if dropped < 4 {
        for (label, word) in [("Effects", "uses"), ("Permits", "permits")] {
            let effects: Vec<_> = values(label).map(String::as_str).collect();
            if !effects.is_empty() {
                write!(
                    output,
                    " {word} {{ {} }}",
                    terminal_field(&effects.join(", "))
                )
                .unwrap();
            }
        }
    }
    output.push('\n');
    if dropped < 2 {
        for (label, word) in [
            ("Requires", "requires"),
            ("Invariants", "requires"),
            ("Ensures", "ensures"),
        ] {
            for clause in values(label) {
                writeln!(output, "    {word} {}", terminal_field(clause)).unwrap();
            }
        }
    }
}
