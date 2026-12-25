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
use super::Function;

/// The words that begin a quantifier, and the names of its functions.
pub const WORDS: [&str; 2] = ["forall", "exists"];
/// What the name of the function for one index ends in.
pub const AT: &str = "_at";

/// The quantifier and its number, of the function that runs it or of the
/// function for one index: `forall_3`, `exists_1_at`.
pub fn named(name: &str) -> Option<(&'static str, usize)> {
    let name = name.strip_suffix(AT).unwrap_or(name);
    let (word, number) = name.split_once('_')?;
    let word = WORDS.into_iter().find(|known| *known == word)?;
    let parsed: usize = number.parse().ok()?;
    (format!("{parsed}") == number).then_some((word, parsed))
}

/// Whether the parser added `function` for a quantifier.
pub fn is_check(function: &Function) -> bool {
    named(&function.name).is_some()
}

/// Whether the parser added `function` for a quantifier or a loop invariant,
/// so that it is no function of the source.
pub fn is_minted(function: &Function) -> bool {
    is_check(function) || super::loop_invariants::is_check(function)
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
    }
}
