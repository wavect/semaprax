//! Portable source for one bounded search with an explicit work cutoff.
//!
//! The tail calls `leaf(seed: i64) -> i64` and
//! `combine(left: i64, right: i64) -> i64` from the module it is appended to.
//! That module must not declare `main` or any `search_*` function below.
//!
//! Logical points number the serial depth-first walk from zero: enter a node,
//! visit its left and right children, join it. Exactly the points below the
//! cutoff pass. The cutoff is a literal, so replay reads no clock or token.

const TEMPLATE: &str = r#"
// A leaf that was entered always runs, so its failure is selected before a
// cutoff at its join point can suppress the value.
@id("search.projection.leaf")
fn search_leaf(seed: i64, point: i64) -> i64
{
    let value = leaf(seed);
    if point + 1 < @CUTOFF@ { value } else { 0 }
}

// The join point follows every point of both children. If it passes, neither
// child was cut short and both inputs are real results.
@id("search.projection.combine")
fn search_combine(left: i64, right: i64, point: i64) -> i64
{
    if point < @CUTOFF@ { combine(left, right) } else { 0 }
}

// This subtree owns the points from `point` up to `point + width`. Its first
// is the enter point and its last is the join point. The children split the
// rest evenly. Source order selects a left failure before a right one.
@id("search.projection.tree")
fn search_tree(depth: i64, seed: i64, point: i64, width: i64) -> i64
    requires depth >= 0 && depth <= 7
    decreases depth
{
    if point >= @CUTOFF@ { 0 } else {
        if depth == 0 { search_leaf(seed, point) } else {
            let smaller = depth - 1;
            let half = width / 2 - 1;
            let left_seed = seed * 2;
            let right_seed = left_seed + 1;
            let left_point = point + 1;
            let right_point = left_point + half;
            let join_point = right_point + half;
            tasks {
                let a = search_tree(smaller, left_seed, left_point, half);
                let b = search_tree(smaller, right_seed, right_point, half);
                let c = search_combine(a, b, join_point);
                join c
            }
        }
    }
}

// A cut search reports -1 - cutoff. A complete search may return that value
// too, so the caller decides completion from the cutoff and not from this.
@id("search.projection.main")
fn main() -> i64
{
    let value = search_tree(@DEPTH@, 1, 0, @WIDTH@);
    if @CUTOFF@ >= @WIDTH@ { value } else { 0 - 1 - @CUTOFF@ }
}
"#;

/// The source to append for a tree of height `depth` (0 through 7). `cutoff`
/// is the number of logical points that pass. Larger values than the tree has
/// points mean a complete search and produce the same source.
pub(super) fn project(depth: usize, cutoff: usize) -> String {
    debug_assert!(depth <= 7, "the caller admits the height");
    // Two points for each of the 2^(depth + 1) - 1 nodes.
    let width = 2 * ((1usize << (depth + 1)) - 1);
    TEMPLATE
        .replace("@DEPTH@", &depth.to_string())
        .replace("@WIDTH@", &width.to_string())
        .replace("@CUTOFF@", &cutoff.min(width).to_string())
}
