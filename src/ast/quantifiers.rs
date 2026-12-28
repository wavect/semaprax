//! `forall i in a..b: p` and `exists i in a..b: p` in a contract clause.
//!
//! ```text
//! requires forall i in 0..n: i * k < 10      requires forall_1(0, n, k)
//!
//! fn forall_1_at(i: i64, k: i64) -> bool requires i * k < 10 { true }
//! fn forall_1(quantified_low: i64, quantified_high: i64, k: i64) -> bool {
//!     let mut quantified_at: i64 = quantified_low;
//!     while quantified_at < quantified_high {
//!         let quantified_held = forall_1_at(quantified_at, k);
//!         quantified_at += 1;
//!     }
//!     true
//! }
//! ```
//!
//! The parser writes two functions per clause into the token stream
//! (`parser::quantifiers`), so checking, every engine and `properties` run a
//! quantifier as the loop that it is, within the step limit of a loop, and a
//! false `forall` is the false `requires` of `forall_1_at`, whose arguments
//! name the index. `fmt` writes the clause back from the two functions.
use std::collections::BTreeSet;

use super::{Expr, ExprKind, Function, Program};

/// The words that begin a quantifier, and the names of its functions.
pub const WORDS: [&str; 2] = ["forall", "exists"];
/// What the name of the function for one index ends in.
pub const AT: &str = "_at";
/// How deep one quantifier stands in others, at least, to find its function.
const DEPTH: usize = 32;

/// The quantifier and its number, of the function that runs it or of the
/// function for one index: `forall_3`, `exists_1_at`.
pub fn named(name: &str) -> Option<(&'static str, usize)> {
    let name = name.strip_suffix(AT).unwrap_or(name);
    let (word, number) = name.split_once('_')?;
    let word = WORDS.into_iter().find(|known| *known == word)?;
    let parsed: usize = number.parse().ok()?;
    (format!("{parsed}") == number).then_some((word, parsed))
}

/// The identities of the functions of a quantifier begin like this.
pub(crate) const PREFIX: &str = "quantifier:";
/// The phase of a quantifier that is a value and no clause.
pub(crate) const BODY: &str = "body";
/// The phase of a quantifier in a loop invariant.
pub(crate) const INVARIANT: &str = "invariant";
/// In a function of a quantifier, `result` has this name.
pub const RESULT: &str = "quantified_result";

/// What the identity of a function of a quantifier says.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Check<'a> {
    /// `forall` or `exists`.
    pub word: &'static str,
    /// `requires`, `ensures`, `invariant` or `body`: where it is written.
    pub phase: &'a str,
    /// The function that it is written in.
    pub function: &'a str,
    /// Whether this is the function for one index.
    pub each: bool,
}

/// The identity of the function `name` of a quantifier in `phase` of
/// `function`: `quantifier:requires:app.f#forall_1_at`.
pub(crate) fn identity(phase: &str, function: &str, name: &str) -> String {
    format!("{PREFIX}{phase}:{function}#{name}")
}

/// The quantifier with the identity `id`, or nothing for any other function.
pub fn check(id: &str) -> Option<Check<'_>> {
    let (phase, rest) = id.strip_prefix(PREFIX)?.split_once(':')?;
    let (function, name) = rest.rsplit_once('#')?;
    let (word, _) = named(name)?;
    Some(Check {
        word,
        phase,
        function,
        each: name.ends_with(AT),
    })
}

/// Whether the parser added `function` for a quantifier.
pub fn is_check(function: &Function) -> bool {
    check(&function.stable_id).is_some()
}

/// Whether the parser added `function` for a quantifier or a loop invariant,
/// so that it is no function of the source.
pub fn is_minted(function: &Function) -> bool {
    is_check(function) || super::loop_invariants::is_check(function)
}

/// Whether `clause` has a quantifier, which a run shows and no proof does.
pub fn reads(program: &Program, clause: &Expr) -> bool {
    let mut found = false;
    clause.visit_calls(&mut |name, _| {
        if !found && named(name).is_some() {
            found = program
                .functions
                .iter()
                .any(|f| f.name == name && is_check(f));
        }
    });
    found
}

/// A provisional vector result may be lent to its own postcondition's
/// loop. A similarly named predicate or per-index check has no such loan.
pub(crate) fn lends_result(id: &str, name: &str, owner: &str) -> bool {
    check(id).is_some_and(|site| {
        !site.each
            && site.phase == "ensures"
            && site.function == owner
            && id
                .rsplit_once('#')
                .is_some_and(|(_, helper)| helper == name)
    })
}

/// Retain the actual captures when reconstructing a diagnostic. In an
/// inner clause the caller may itself be the check for an outer index.
fn invocation<'a>(
    program: &'a Program,
    each: &Function,
    text: &impl Fn(&Expr) -> String,
) -> Option<(&'a Function, String, Option<usize>)> {
    let name = each.name.strip_suffix(AT)?;
    for caller in &program.functions {
        if caller.name == name || caller.name == each.name {
            continue;
        }
        let clauses = caller.requires.iter().chain(&caller.ensures);
        for within in clauses.chain(std::iter::once(&caller.body)) {
            let mut found = None;
            within.visit_all_nodes(&mut |node| {
                if let ExprKind::Call {
                    name: called, args, ..
                } = &node.kind
                {
                    if found.is_none() && called == name && args.len() >= 2 {
                        let result = args[2..].iter().position(
                            |arg| matches!(&arg.kind, ExprKind::Var(name) if name == "result"),
                        );
                        found = Some((caller, text(node), result));
                    }
                }
            });
            if found.is_some() {
                return found;
            }
        }
    }
    None
}

fn calls(within: &Expr, name: &str) -> bool {
    let mut found = false;
    within.visit_calls(&mut |called, _| found |= called == name);
    found
}

/// The phase in which `function` calls `name`.
fn site(function: &Function, name: &str) -> Option<&'static str> {
    for (phase, clauses) in [
        ("requires", &function.requires),
        ("ensures", &function.ensures),
    ] {
        if clauses.iter().any(|clause| calls(clause, name)) {
            return Some(phase);
        }
    }
    if !calls(&function.body, name) {
        return None;
    }
    // A loop check takes its clause as its argument.
    let mut invariant = false;
    function.body.visit_all_nodes(&mut |node| {
        if let ExprKind::Call {
            name: check, args, ..
        } = &node.kind
        {
            invariant |= (check.is_empty() || check.starts_with("loop_invariant_"))
                && args.iter().any(|argument| calls(argument, name));
        }
    });
    Some(if invariant { INVARIANT } else { BODY })
}

/// Give the functions of the quantifiers of `program` their identities, which
/// say where each quantifier is written. A quantifier inside another is
/// written where the outer one is.
pub(crate) fn identify(program: &mut Program, generated: &BTreeSet<String>) {
    if generated.is_empty() {
        return;
    }
    let mut identities: Vec<(usize, String)> = Vec::new();
    for (index, function) in program.functions.iter().enumerate() {
        if !generated.contains(&function.name) {
            continue;
        }
        // The function with the loop is called where the quantifier stands,
        // and it alone calls the function for one index.
        let mut name = function
            .name
            .strip_suffix(AT)
            .unwrap_or(&function.name)
            .to_owned();
        let mut owner = None;
        // A quantifier inside another: at most as deep as the file has them.
        for _ in 0..program.functions.len() {
            let caller = (program.functions.iter())
                .filter(|caller| caller.name != name && caller.name != format!("{name}{AT}"))
                .find_map(|caller| Some((caller, site(caller, &name)?)));
            let Some((caller, phase)) = caller else {
                break;
            };
            if !generated.contains(&caller.name) {
                owner = Some((phase, caller.stable_id.clone()));
                break;
            }
            name = caller
                .name
                .strip_suffix(AT)
                .unwrap_or(&caller.name)
                .to_owned();
        }
        if let Some((phase, owner)) = owner {
            identities.push((index, identity(phase, &owner, &function.name)));
        }
    }
    if identities.is_empty() {
        return;
    }
    for (index, identity) in identities {
        let function = &mut program.functions[index];
        function.stable_id = identity;
        // As stable as the identity of the function that has the clause.
        function.explicit_id = true;
    }
    // A parse supplies library functions after expanding quantifiers. In
    // canonical text the same library functions are explicit, so they come
    // before the expansion. Give both parses the same declaration order,
    // preserving the relative order of authors' functions and of helpers.
    program.functions.sort_by_key(is_check);
}

/// The condition of the function for one index.
fn condition(each: &Function) -> &Expr {
    let clause = each.requires.first().or(each.ensures.first());
    clause.unwrap_or(match &each.body.kind {
        ExprKind::Block { statements, tail } if statements.is_empty() => tail,
        _ => &each.body,
    })
}

/// The quantifiers of `program`, as `text` prints their conditions.
pub fn written(program: &Program, text: &impl Fn(&Expr) -> String) -> Vec<Written> {
    let each = |function: &Function| {
        Some(Written {
            name: function.name.strip_suffix(AT)?.to_owned(),
            variable: function.params.first()?.name.clone(),
            ty: String::new(),
            hard: !function.requires.is_empty() || !function.ensures.is_empty(),
            condition: text(condition(function)),
        })
    };
    let made = |function: &&Function| is_check(function);
    (program.functions.iter().filter(made))
        .filter_map(each)
        .collect()
}

/// The quantifier as its author wrote it, for the function for one index:
/// `forall i in 0..n: i * k < 10`. `text` prints an expression.
pub fn clause(
    program: &Program,
    each: &Function,
    text: impl Fn(&Expr) -> String,
) -> Option<String> {
    check(&each.stable_id).filter(|check| check.each)?;
    let (mut owner, call, _) = invocation(program, each, &text)?;
    let mut clause = respelled(&call, &written(program, &text), Spelling::default(), 0)?;
    // Nested helpers forward an outer result under its existing private
    // name. Find the original capture slot, skipping the index parameter.
    for _ in 0..DEPTH {
        if !is_check(owner) || !clause.contains(RESULT) {
            break;
        }
        let (parent, _, result) = invocation(program, owner, &text)?;
        if let Some(slot) = result {
            clause = restore_result(&clause, &owner.params.get(slot + 1)?.name).into_owned();
            break;
        }
        owner = parent;
    }
    Some(plain(&clause))
}

/// `label`, the text of a clause, with each call of a quantifier of
/// `program` as the quantifier: `!(exists d in 2..n: n % d == 0)`.
pub fn expanded(program: &Program, label: String, text: impl Fn(&Expr) -> String) -> String {
    if !label.contains("forall_") && !label.contains("exists_") {
        return label;
    }
    match respelled(&label, &written(program, &text), Spelling::default(), 0) {
        Some(clause) if clause != label => plain(&clause),
        _ => label,
    }
}

/// Preserve literal bytes and line comments across both formatting and
/// diagnostic projection. A truncated quote cannot justify a replacement.
fn verbatim(text: &str) -> Option<&str> {
    if text.starts_with("//") {
        return Some(&text[..text.find('\n').unwrap_or(text.len())]);
    }
    let quote = text.chars().next()?;
    if !matches!(quote, '"' | '\'') {
        return None;
    }
    let mut escaped = false;
    for (at, ch) in text.char_indices().skip(1) {
        if escaped {
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == quote {
            return Some(&text[..at + ch.len_utf8()]);
        }
    }
    Some(text)
}

/// A helper's result parameter is a bare name. A longer identifier or
/// a field ending in the same bytes belongs to the source.
fn restore_result<'a>(condition: &'a str, parameter: &str) -> std::borrow::Cow<'a, str> {
    if !parameter.starts_with(RESULT) || !condition.contains(parameter) {
        return condition.into();
    }
    let mut text = String::with_capacity(condition.len());
    let mut rest = condition;
    while let Some(c) = rest.chars().next() {
        if let Some(raw) = verbatim(rest) {
            text.push_str(raw);
            rest = &rest[raw.len()..];
        } else if let Some(after) = rest.strip_prefix(parameter).filter(|after| {
            !text.ends_with(is_word)
                && !text.ends_with('.')
                && !after.starts_with(is_word)
                && !after.starts_with('(')
        }) {
            text.push_str("result");
            rest = after;
        } else {
            text.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    text.into()
}

/// `text`, which a report quotes, with the reads of a list as an author
/// writes them: `v[i]` for `vec_get<i64>(v, i)`, `v.len()` for
/// `vec_len<i64>(v)` and `1` for `1usize`.
pub(crate) fn plain(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if let Some(raw) = verbatim(rest) {
            output.push_str(raw);
            rest = &rest[raw.len()..];
            continue;
        }
        let boundary = !output.ends_with(is_word);
        let read = ["vec_get<", "vec_len<"].into_iter().find_map(|call| {
            let typed = rest.strip_prefix(call).filter(|_| boundary)?;
            let open = rest.len() - typed.len() + typed.find(">(")? + 1;
            let (given, length) = arguments(&rest[open..])?;
            let written = match (call, given.as_slice()) {
                ("vec_get<", [list, index]) if list.chars().all(is_word) => {
                    format!("{list}[{}]", plain(index))
                }
                ("vec_len<", [list]) if list.chars().all(is_word) => format!("{list}.len()"),
                _ => return None,
            };
            Some((written, open + length))
        });
        if let Some((written, length)) = read {
            output.push_str(&written);
            rest = &rest[length..];
            continue;
        }
        // The type of a number that its place says.
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let typed = rest[digits..].strip_prefix("usize");
        match typed.filter(|after| boundary && digits > 0 && !after.starts_with(is_word)) {
            Some(after) => {
                output.push_str(&rest[..digits]);
                rest = after;
            }
            None => {
                output.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    output
}

/// One quantifier, by the texts of its function for one index.
#[derive(Clone, Debug)]
pub struct Written {
    /// `forall_1`.
    pub name: String,
    /// The index.
    pub variable: String,
    /// The type of the index, where a text says it.
    pub ty: String,
    /// Whether a false one fails at the index: the condition is a clause of
    /// the function for one index.
    pub hard: bool,
    pub condition: String,
}

/// How a quantifier is written back.
#[derive(Clone, Copy, Debug)]
pub struct Spelling {
    /// `forall x in items: p` where the functions are those of a list.
    pub lists: bool,
    /// `forall i: usize in a..b: p`, with the type of the index.
    pub typed: bool,
}

impl Default for Spelling {
    fn default() -> Self {
        Self {
            lists: true,
            typed: false,
        }
    }
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The name that `text` begins with, when a quantifier has it.
fn name_at(text: &str) -> Option<&str> {
    let end = text.find(|c: char| !is_word(c)).unwrap_or(text.len());
    named(&text[..end]).map(|_| &text[..end])
}

/// The arguments of the call whose `(` is the first byte of `text`, and the
/// length of the call's brackets.
fn arguments(text: &str) -> Option<(Vec<&str>, usize)> {
    let mut found = Vec::new();
    let (mut depth, mut start, mut quoted, mut escaped) = (0usize, 1usize, false, false);
    for (at, c) in text.char_indices() {
        if quoted {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => quoted = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => quoted = true,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    found.push(text[start..at].trim());
                    return Some((found, at + 1));
                }
            }
            ',' if depth == 1 => {
                found.push(text[start..at].trim());
                start = at + 1;
            }
            _ => {}
        }
    }
    None
}

/// Whether `text` has `word` as a whole word.
fn has_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        !text[..at].ends_with(is_word) && !text[at + word.len()..].starts_with(is_word)
    })
}

/// The list that the bounds `low` and `high` are those of: `0` and
/// `items.len()`.
fn list_of<'a>(low: &str, high: &'a str) -> Option<&'a str> {
    if low != "0" && low != "0usize" {
        return None;
    }
    let method = high.strip_suffix(".len()");
    let call =
        (high.strip_prefix("vec_len<")).and_then(|rest| rest.split_once(">(")?.1.strip_suffix(')'));
    let list = method.or(call)?;
    (!list.is_empty() && list.chars().all(is_word)).then_some(list)
}

/// A list index has a numbered suffix only where the unsuffixed name
/// would capture a word of this clause.
fn element_name<'a>(variable: &'a str, list: &str, condition: &str) -> Option<&'a str> {
    if let Some(element) = variable.strip_suffix("_index") {
        return Some(element);
    }
    let (element, suffix) = variable.rsplit_once("_index_")?;
    let number = suffix.parse::<usize>().ok()?;
    let base = format!("{element}_index");
    (number > 0 && (list == base || has_word(condition, &base))).then_some(element)
}

/// `condition` with each read of the element `index` of `list` as `element`,
/// where it reads the index in no other way.
fn of_elements(condition: &str, list: &str, index: &str, element: &str) -> Option<String> {
    use crate::lexer::{lex, TokenKind};
    let tokens = lex(condition, "quantifier").ok()?;
    if has_word(condition, element) {
        crate::parser::quantifiers::shadowed_element(&tokens, element, index)?;
    }
    let direct = format!("{list}[{index}]");
    let tail = format!("{list}, {index})");
    let slot = format!("{}({tail}", crate::vec_ops::string_slot::NAME);
    let mut output = String::with_capacity(condition.len());
    let mut copied = 0;
    // Only identifier tokens start a replacement. Preserve all intervening
    // text verbatim, including quoted examples of the very same read.
    for (at, token) in tokens.iter().enumerate() {
        let TokenKind::Ident(name) = &token.kind else {
            continue;
        };
        let start = token.span.start;
        if start < copied {
            continue;
        }
        let rest = &condition[start..];
        let length = if name == list && rest.starts_with(&direct) {
            direct.len()
        } else if name == crate::vec_ops::string_slot::NAME
            && rest.starts_with(&slot)
            && !matches!(
                tokens[..at].last().map(|t| &t.kind),
                Some(TokenKind::Dot | TokenKind::ColonColon)
            )
        {
            slot.len()
        } else if name == "vec_get" && rest.starts_with("vec_get<") {
            let (typed, arguments) = rest.split_once(">(")?;
            if !typed
                .chars()
                .all(|c| is_word(c) || matches!(c, '<' | '>' | ',' | ' '))
                || !arguments.starts_with(&tail)
            {
                continue;
            }
            typed.len() + 2 + tail.len()
        } else if name == index {
            return None;
        } else {
            continue;
        };
        output.push_str(&condition[copied..start]);
        output.push_str(element);
        copied = start + length;
    }
    output.push_str(&condition[copied..]);
    Some(output)
}

/// `text` with each call of a quantifier as its clause.
pub fn respelled(
    text: &str,
    clauses: &[Written],
    spelling: Spelling,
    depth: usize,
) -> Option<String> {
    spell(text, clauses, spelling, depth, false)
}

/// [`respelled`]; `inside` says that `text` is the condition of a quantifier
/// that fails at its index, which is a clause of a function.
fn spell(
    text: &str,
    clauses: &[Written],
    spelling: Spelling,
    depth: usize,
    inside: bool,
) -> Option<String> {
    if depth > DEPTH {
        return None;
    }
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let boundary = !output.ends_with(is_word);
        if let Some(raw) = verbatim(rest) {
            output.push_str(raw);
            rest = &rest[raw.len()..];
            continue;
        }
        let called = boundary
            .then(|| name_at(rest))
            .flatten()
            .filter(|name| rest[name.len()..].starts_with('('));
        let clause = called.and_then(|name| clauses.iter().find(|known| known.name == name));
        let Some(known) = clause else {
            let c = rest.chars().next()?;
            output.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        };
        let (given, length) = arguments(&rest[known.name.len()..])?;
        let [low, high, captures @ ..] = given.as_slice() else {
            return None;
        };
        let word = named(&known.name)?.0;
        let low = respelled(low, clauses, spelling, depth + 1)?;
        let high = respelled(high, clauses, spelling, depth + 1)?;
        let variable = &known.variable;
        let mut condition = spell(&known.condition, clauses, spelling, depth + 1, known.hard)?;
        // Restore only the helper whose caller passed the provisional
        // result. Nested calls forward the alias unchanged. Expand them
        // first so their binders are visible to the same fresh-name rule.
        if captures.contains(&"result") {
            let tokens = if WORDS.iter().any(|word| has_word(&condition, word)) {
                crate::lexer::lex(&condition, "quantifier").ok()?
            } else {
                Vec::new()
            };
            let parameter = crate::parser::quantifiers::result_parameter(
                variable,
                captures.iter().copied(),
                &tokens,
            );
            condition = restore_result(&condition, &parameter).into_owned();
        }
        let list = list_of(&low, &high).filter(|_| spelling.lists);
        let listed = list.and_then(|list| {
            let element = element_name(variable, list, &condition)?;
            let condition = of_elements(&condition, list, variable, element)?;
            Some(format!("{word} {element} in {list}: {condition}"))
        });
        let clause = listed.unwrap_or_else(|| {
            let ty = match (spelling.typed, known.ty.as_str()) {
                (false, _) | (true, "") => String::new(),
                (true, ty) => format!(": {ty}"),
            };
            format!("{word} {variable}{ty} in {low}..{high}: {condition}")
        });
        rest = &rest[known.name.len() + length..];
        // The condition runs to the end of its clause, which these end.
        let after = rest.trim_start();
        let last = after.is_empty() || after.starts_with(['{', ';', ')', ',']);
        // A `forall` that only gives its value stands in parentheses where
        // it would be the clause itself, which fails at the index.
        let stated = inside
            || ["requires", "ensures", "invariant"]
                .iter()
                .any(|clause| has_word(&output, clause));
        let value = word == "forall" && !known.hard && stated;
        let own = output.ends_with('(') && after.starts_with(')');
        if own || last && !output.ends_with('!') && !value {
            output.push_str(&clause);
        } else {
            output.push('(');
            output.push_str(&clause);
            output.push(')');
        }
    }
    Some(output)
}

#[cfg(test)]
mod tests {
    use super::named;

    #[test]
    fn a_name_says_the_quantifier_and_its_number() {
        assert_eq!(named("forall_3"), Some(("forall", 3)));
        assert_eq!(named("exists_1_at"), Some(("exists", 1)));
        for other in ["forall", "forall_x", "forall_01", "all_1", "exists_1_of"] {
            assert_eq!(named(other), None, "{other}");
        }
        let id = super::identity("ensures", "auto:main.f", "forall_2_at");
        let check = super::check(&id).unwrap();
        assert_eq!(
            (check.word, check.phase, check.function, check.each),
            ("forall", "ensures", "auto:main.f", true)
        );
        assert_eq!(super::check("auto:main.forall_2_at"), None);
    }

    #[test]
    fn only_the_exact_borrowed_text_slot_becomes_an_element() {
        let render = |text| super::of_elements(text, "paths", "p_index", "p");
        let literal = r#""vec_str_at(paths, p_index)" != vec_str_at(other, 0usize)"#;
        let condition = format!("allowed(vec_str_at(paths, p_index)) && {literal}");
        assert_eq!(render(&condition), Some(format!("allowed(p) && {literal}")));
        for condition in [
            "allowed(vec_str_at(paths, p_index)) && p_index > 0usize",
            "allowed(vec_str_at(paths, p_index + 1usize))",
            "allowed(vec_str_at(other, p_index))",
            "other.vec_str_at(paths, p_index)",
            "my_vec_str_at(paths, p_index)",
        ] {
            assert_eq!(render(condition), None, "{condition}");
        }
    }

    #[test]
    fn a_call_is_written_as_its_quantifier() {
        use super::{respelled, Spelling, Written};
        let one = |name: &str, variable: &str, condition: &str| Written {
            name: name.to_owned(),
            variable: variable.to_owned(),
            ty: "usize".to_owned(),
            hard: name != "forall_2",
            condition: condition.to_owned(),
        };
        let clauses = [
            one("forall_1", "i", "forall_2(0, vec_len<i64>(v), i, v)"),
            one("forall_2", "j", "i == j || v[i] != v[j]"),
            one("exists_3", "x_index", "vec_get<i64>(v, x_index) == 0"),
        ];
        let lists = Spelling::default();
        for (lowered, clause) in [
            (r#"println("forall_1(0, 3)"); // exists_3(0, 3)"#, r#"println("forall_1(0, 3)"); // exists_3(0, 3)"#),
            (
                "requires forall_1(0, v.len(), v)",
                "requires forall i in 0..v.len(): (forall j in 0..vec_len<i64>(v): i == j || v[i] != v[j])",
            ),
            (
                "requires !exists_3(0, v.len(), v) && n > 0",
                "requires !(exists x in v: x == 0) && n > 0",
            ),
            ("requires (exists_3(0, v.len(), v))", "requires (exists x in v: x == 0)"),
            (
                "requires n > 0 && forall_2(0, n, i, v)",
                "requires n > 0 && (forall j in 0..n: i == j || v[i] != v[j])",
            ),
            (
                "let all = forall_2(0, n, i, v);",
                "let all = forall j in 0..n: i == j || v[i] != v[j];",
            ),
        ] {
            assert_eq!(respelled(lowered, &clauses, lists, 0).as_deref(), Some(clause));
        }
        assert_eq!(
            super::plain("forall i in 1usize..vec_len<i64>(result): vec_get<i64>(result, i - 1usize) <= vec_get<i64>(result, i)"),
            "forall i in 1..result.len(): result[i - 1] <= result[i]"
        );
        let typed = Spelling {
            lists: false,
            typed: true,
        };
        assert_eq!(
            respelled("requires exists_3(0, n, v)", &clauses, typed, 0).as_deref(),
            Some("requires exists x_index: usize in 0..n: vec_get<i64>(v, x_index) == 0")
        );
    }
}
