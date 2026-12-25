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
pub fn reads(clause: &Expr) -> bool {
    let mut found = false;
    clause.visit_calls(&mut |name, _| found |= named(name).is_some());
    found
}

/// The two bounds of the first call of `name` in `within`, as `text` prints
/// them.
fn bounds(within: &Expr, name: &str, text: &impl Fn(&Expr) -> String) -> Option<(String, String)> {
    let mut found = None;
    within.visit_all_nodes(&mut |node| {
        if let ExprKind::Call {
            name: called, args, ..
        } = &node.kind
        {
            if found.is_none() && called == name && args.len() >= 2 {
                found = Some((text(&args[0]), text(&args[1])));
            }
        }
    });
    found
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
pub(crate) fn identify(program: &mut Program) {
    let mut identities: Vec<(usize, String)> = Vec::new();
    for (index, function) in program.functions.iter().enumerate() {
        let Some((_, number)) = named(&function.name) else {
            continue;
        };
        // The function with the loop is called where the quantifier stands,
        // and it alone calls the function for one index.
        let mut name = function
            .name
            .strip_suffix(AT)
            .unwrap_or(&function.name)
            .to_owned();
        let mut owner = None;
        // A quantifier inside another: at most as deep as the file has them.
        for _ in 0..=number.max(DEPTH) {
            let caller = (program.functions.iter())
                .filter(|caller| caller.name != name && caller.name != format!("{name}{AT}"))
                .find_map(|caller| Some((caller, site(caller, &name)?)));
            let Some((caller, phase)) = caller else {
                break;
            };
            if named(&caller.name).is_none() {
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
    for (index, identity) in identities {
        let function = &mut program.functions[index];
        function.stable_id = identity;
        // As stable as the identity of the function that has the clause.
        function.explicit_id = true;
    }
}

/// The quantifier as its author wrote it, for the function for one index:
/// `forall i in 0..n: i * k < 10`. `text` prints an expression.
pub fn clause(
    program: &Program,
    each: &Function,
    text: impl Fn(&Expr) -> String,
) -> Option<String> {
    let check = check(&each.stable_id).filter(|check| check.each)?;
    let name = each.name.strip_suffix(AT)?;
    let (low, high) = (program.functions.iter())
        .filter(|caller| caller.name != name && caller.name != each.name)
        .find_map(|caller| {
            let clauses = caller.requires.iter().chain(&caller.ensures);
            let mut within = clauses.chain(std::iter::once(&caller.body));
            within.find_map(|within| bounds(within, name, &text))
        })?;
    let condition = each.requires.first().unwrap_or(&each.body);
    let condition = text(condition).replace(RESULT, "result");
    let variable = &each.params.first()?.name;
    Some(format!(
        "{} {variable} in {low}..{high}: {condition}",
        check.word
    ))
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
}
