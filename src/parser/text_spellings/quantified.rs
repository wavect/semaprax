//! `fmt` writes a quantifier back: the call and the two functions that the
//! parser made of `forall i in a..b: p` ([`crate::ast::quantifiers`]) are
//! that clause again, when a parse of the text with it prints the same
//! program. The text with everything has the clause already, so the texts of
//! a Project and every shorter text have it.

use crate::ast::quantifiers::{named, plain, respelled, Spelling, Written, AT};

/// The identity that the parser gives a function of a quantifier, as a text
/// with everything has it: no text of an author.
fn helper_id(line: &str) -> Option<&str> {
    let id = line.strip_prefix("@id(\"")?.strip_suffix("\")")?;
    crate::ast::quantifiers::check(id)?;
    Some(id)
}

/// The spellings to try, the one nearest to the author's first: a list by its
/// elements, a range without the type of its index, then each with the type.
const SPELLINGS: [Spelling; 4] = [
    Spelling {
        lists: true,
        typed: false,
    },
    Spelling {
        lists: false,
        typed: false,
    },
    Spelling {
        lists: true,
        typed: true,
    },
    Spelling {
        lists: false,
        typed: true,
    },
];

/// The name that `text` begins with, when a quantifier has it.
fn name_at(text: &str) -> Option<&str> {
    let end = text
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(text.len());
    named(&text[..end]).map(|_| &text[..end])
}

/// The lines of `text` without the functions of the quantifiers, and the
/// quantifiers; nothing where it has none or one that has another form than
/// the parser gives it.
fn parted(text: &str) -> Option<(Vec<&str>, Vec<Written>)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut kept: Vec<&str> = Vec::with_capacity(lines.len());
    let mut clauses = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at];
        let Some(name) = line.strip_prefix("fn ").and_then(name_at) else {
            kept.push(line);
            at += 1;
            continue;
        };
        // The name alone can belong to a declaration in the source.
        let supplied = kept
            .last()
            .and_then(|line| helper_id(line))
            .and_then(|id| id.rsplit_once('#'))
            .is_some_and(|(_, helper)| helper == name);
        if !supplied {
            kept.push(line);
            at += 1;
            continue;
        }
        let open = (at..lines.len()).find(|index| lines[*index] == "{")?;
        let close = (open..lines.len()).find(|index| lines[*index] == "}")?;
        if let Some(each) = name.strip_suffix(AT) {
            let header = &line["fn ".len() + name.len()..];
            let (variable, rest) = header.strip_prefix('(')?.split_once(':')?;
            let ty = rest.split([',', ')']).next()?.trim();
            let stated: Vec<&str> = lines[at + 1..open]
                .iter()
                .filter_map(|line| {
                    let line = line.trim();
                    (line.strip_prefix("requires ")).or(line.strip_prefix("ensures "))
                })
                .collect();
            let (hard, condition) = match (stated.as_slice(), &lines[open + 1..close]) {
                ([one], _) => (true, one.trim()),
                ([], [one]) => (false, one.trim()),
                _ => return None,
            };
            clauses.push(Written {
                name: each.to_owned(),
                variable: variable.trim().to_owned(),
                ty: ty.to_owned(),
                hard,
                condition: condition.to_owned(),
            });
        }
        // Its identity, which the parser gives it, and the empty line in
        // front of it go with the function.
        kept.pop();
        if kept.last().is_some_and(|line| line.is_empty()) {
            kept.pop();
        }
        at = close + 1;
    }
    (!clauses.is_empty()).then_some((kept, clauses))
}

/// `lowered`, the text of a program with everything, with every quantifier
/// as its clause and without the functions of the quantifiers: the first
/// spelling that `again`, the text with everything of a source, reads back as
/// `lowered`. So every text of `fmt` has the clause of the author, and none
/// has the functions that check it. `Err` where no spelling is read back.
pub(crate) fn clauses_written(
    lowered: String,
    again: impl Fn(&str) -> Option<String>,
) -> Result<String, ()> {
    checked(lowered, |candidate, original| {
        again(candidate).as_deref() == Some(original)
    })
}

/// When omitting a supplied library, the candidate must expand to the full
/// file, including the omitted declarations. Always restore the clauses
/// before trying the candidate.
pub(super) fn checked(lowered: String, fits: impl Fn(&str, &str) -> bool) -> Result<String, ()> {
    let Some((kept, clauses)) = parted(&lowered) else {
        // No quantifier, or functions that are not the parser's.
        let made = lowered.lines().any(|line| helper_id(line).is_some());
        return if made { Err(()) } else { Ok(lowered) };
    };
    let mut tried: Vec<String> = Vec::new();
    for spelling in SPELLINGS {
        let mut output = String::with_capacity(lowered.len());
        let mut readable = String::with_capacity(lowered.len());
        let lines = kept.iter().try_for_each(|line| {
            let spelled = respelled(line, &clauses, spelling, 0)?;
            // A canonical result read uses vec_get/vec_len. Prefer the
            // indexed spelling and inferred usize only on reconstructed
            // lines and only when the complete lowered program agrees.
            if spelled != *line {
                readable.push_str(&plain(&spelled));
            } else {
                readable.push_str(line);
            }
            readable.push('\n');
            output.push_str(&spelled);
            output.push('\n');
            Some(())
        });
        if lines.is_none() {
            continue;
        }
        for candidate in [readable, output] {
            if tried.contains(&candidate) {
                continue;
            }
            if fits(&candidate, &lowered) {
                return Ok(candidate);
            }
            tried.push(candidate);
        }
    }
    Err(())
}
