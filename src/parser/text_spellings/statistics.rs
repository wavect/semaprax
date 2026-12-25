//! `vec_mean_f64`, `vec_median_f64`, `vec_quantile_f64`, `vec_variance_f64`,
//! `vec_stddev_f64`, and `vec_min_*` and `vec_max_*`, provided functions of
//! `split` (`docs/NUMERIC-FUNCTIONS-V1.md`, statistics of a vector).
//!
//! They use only operations that IEEE-754 rounds exactly, in the order of the
//! elements or of `vec_sort`, so every engine computes the same bits. An empty
//! vector fails the contract, and a NaN among the elements gives NaN: the sort
//! would put it at an end and answer from the others.
//!
//! The functions share their work through the `_part_` ones: a file may declare
//! a `vec_mean_f64` of its own, and the variance must not call it (`clash`).

use crate::ast::Type;

use super::split::Function;

/// The function of `method` over a vector of `element`, with the number of
/// its arguments.
pub(in crate::parser) fn named(
    method: &str,
    arguments: usize,
    element: &Type,
) -> Option<&'static str> {
    Some(match (method, arguments, element) {
        ("mean", 0, Type::F64) => "vec_mean_f64",
        ("median", 0, Type::F64) => "vec_median_f64",
        ("quantile", 1, Type::F64) => "vec_quantile_f64",
        ("variance", 0, Type::F64) => "vec_variance_f64",
        ("stddev", 0, Type::F64) => "vec_stddev_f64",
        ("min", 0, Type::F64) => "vec_min_f64",
        ("max", 0, Type::F64) => "vec_max_f64",
        ("min", 0, Type::I64) => "vec_min_i64",
        ("max", 0, Type::I64) => "vec_max_i64",
        _ => return None,
    })
}

/// The square root of the variance, rounded once more.
const STDDEV_SOURCE: &str = r#"
@id("MODULE.vec_stddev_f64")
fn vec_stddev_f64(values: borrow Vec<f64>) -> f64
    requires vec_len<f64>(values) >= 2usize
{
    f64_sqrt(vec_variance_part_f64(values))
}
"#;

const VARIANCE_SOURCE: &str = r#"
@id("MODULE.vec_variance_f64")
fn vec_variance_f64(values: borrow Vec<f64>) -> f64
    requires vec_len<f64>(values) >= 2usize
{
    vec_variance_part_f64(values)
}
"#;

/// Of a sample: the squares divided by one less than the count. `drift` would
/// be zero for the exact mean and corrects for the rounded one. A sum of
/// squares beyond `f64` is infinity.
const VARIANCE_PART_SOURCE: &str = r#"
@id("MODULE.vec_variance_part_f64")
fn vec_variance_part_f64(values: borrow Vec<f64>) -> f64
{
    let count = f64_from_i64(i64_from_usize(vec_len<f64>(values)));
    let middle = vec_mean_part_f64(values);
    let mut total = 0.0;
    let mut lost = 0.0;
    let mut drift = 0.0;
    for value in values {
        let apart = value - middle;
        let square = apart * apart;
        let next = total + square;
        let part = next - total;
        lost = lost + ((total - (next - part)) + (square - part));
        total = next;
        drift = drift + apart;
    }
    if !(total <= 1.7976931348623157e308) {
        return total;
    }
    (total + (lost - drift * drift / count)) / (count - 1.0)
}
"#;

const MEAN_SOURCE: &str = r#"
@id("MODULE.vec_mean_f64")
fn vec_mean_f64(values: borrow Vec<f64>) -> f64
    requires vec_len<f64>(values) > 0usize
{
    vec_mean_part_f64(values)
}
"#;

/// The sum from the first element on, with what each `+` lost added up beside
/// it, then a quotient that its own remainder corrects. Equal elements give
/// exactly that element. A sum beyond `f64` stays infinite.
const MEAN_PART_SOURCE: &str = r#"
@id("MODULE.vec_mean_part_f64")
fn vec_mean_part_f64(values: borrow Vec<f64>) -> f64
{
    let count = f64_from_i64(i64_from_usize(vec_len<f64>(values)));
    let mut total = 0.0;
    let mut lost = 0.0;
    for value in values {
        let next = total + value;
        let part = next - total;
        lost = lost + ((total - (next - part)) + (value - part));
        total = next;
    }
    let mean = total / count;
    if !(f64_abs(total) <= 1.0e290) {
        return mean;
    }
    let whole = mean * count;
    let left = (total - whole) - f64_product_error(mean, count);
    mean + (left + lost) / count
}
"#;

/// The middle element, or halfway between the two middle ones.
const MEDIAN_SOURCE: &str = r#"
@id("MODULE.vec_median_f64")
fn vec_median_f64(values: borrow Vec<f64>) -> f64
    requires vec_len<f64>(values) > 0usize
{
    vec_quantile_part_f64(values, 0.5)
}
"#;

const QUANTILE_SOURCE: &str = r#"
@id("MODULE.vec_quantile_f64")
fn vec_quantile_f64(values: borrow Vec<f64>, share: f64) -> f64
    requires vec_len<f64>(values) > 0usize
    requires share >= 0.0 && share <= 1.0
{
    vec_quantile_part_f64(values, share)
}
"#;

/// At the place `share * (len - 1)` of the sorted elements, on the line between
/// the two neighbours. The two products cannot overflow, and equal neighbours
/// skip them, which also keeps an infinity from becoming NaN.
const QUANTILE_PART_SOURCE: &str = r#"
@id("MODULE.vec_quantile_part_f64")
fn vec_quantile_part_f64(values: borrow Vec<f64>, share: f64) -> f64
{
    let size = vec_len<f64>(values);
    let mut sorted = vec_with_capacity<f64>(size);
    for value in values {
        if value != value {
            return value;
        }
        sorted = vec_push<f64>(sorted, value);
    }
    sorted = vec_sort<f64>(sorted);
    let place = share * f64_from_i64(i64_from_usize(size - 1usize));
    let below = f64_floor(place);
    let at = usize_from_i64(i64_from_f64(below));
    let low = vec_get<f64>(sorted, at);
    let weight = place - below;
    if weight == 0.0 {
        return low;
    }
    let high = vec_get<f64>(sorted, at + 1usize);
    if low == high {
        return low;
    }
    let between = low * (1.0 - weight) + high * weight;
    if between < low { low } else if between > high { high } else { between }
}
"#;

/// The first of the smallest elements, or the first NaN.
const MIN_F64_SOURCE: &str = r#"
@id("MODULE.vec_min_f64")
fn vec_min_f64(values: borrow Vec<f64>) -> f64
    requires vec_len<f64>(values) > 0usize
{
    let mut least = vec_get<f64>(values, 0usize);
    for value in values {
        if value < least || value != value {
            least = value;
        }
    }
    least
}
"#;

/// The first of the largest elements, or the first NaN.
const MAX_F64_SOURCE: &str = r#"
@id("MODULE.vec_max_f64")
fn vec_max_f64(values: borrow Vec<f64>) -> f64
    requires vec_len<f64>(values) > 0usize
{
    let mut most = vec_get<f64>(values, 0usize);
    for value in values {
        if value > most || value != value {
            most = value;
        }
    }
    most
}
"#;

const MIN_I64_SOURCE: &str = r#"
@id("MODULE.vec_min_i64")
fn vec_min_i64(values: borrow Vec<i64>) -> i64
    requires vec_len<i64>(values) > 0usize
{
    let mut least = vec_get<i64>(values, 0usize);
    for value in values {
        if value < least {
            least = value;
        }
    }
    least
}
"#;

const MAX_I64_SOURCE: &str = r#"
@id("MODULE.vec_max_i64")
fn vec_max_i64(values: borrow Vec<i64>) -> i64
    requires vec_len<i64>(values) > 0usize
{
    let mut most = vec_get<i64>(values, 0usize);
    for value in values {
        if value > most {
            most = value;
        }
    }
    most
}
"#;

/// Name, the method that `method_calls` reads for it, and source. A function
/// stands before those that it calls; the last ones are in `transcendental`.
pub(super) const FUNCTIONS: [Function; 12] = [
    ("vec_stddev_f64", "stddev", STDDEV_SOURCE),
    ("vec_variance_f64", "variance", VARIANCE_SOURCE),
    ("vec_variance_part_f64", "", VARIANCE_PART_SOURCE),
    ("vec_mean_f64", "mean", MEAN_SOURCE),
    ("vec_mean_part_f64", "", MEAN_PART_SOURCE),
    ("vec_median_f64", "median", MEDIAN_SOURCE),
    ("vec_quantile_f64", "quantile", QUANTILE_SOURCE),
    ("vec_quantile_part_f64", "", QUANTILE_PART_SOURCE),
    ("vec_min_f64", "min", MIN_F64_SOURCE),
    ("vec_max_f64", "max", MAX_F64_SOURCE),
    ("vec_min_i64", "min", MIN_I64_SOURCE),
    ("vec_max_i64", "max", MAX_I64_SOURCE),
];
