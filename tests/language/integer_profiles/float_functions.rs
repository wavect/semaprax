//! Numeric Functions v1: exact `f64` functions agree on every backend.
use super::super::owned_string_loops_v1::support::Fixture;
use super::{checked_program, parity_cases};
use semaprax::graph;

const SOURCE: &str = r#"module test.float_functions;
@id("float.rounding") fn rounding() -> i64 {
    let floors = f64_floor(2.5) == 2.0 && f64_floor(-2.5) == -3.0 && f64_floor(0.5) == 0.0 && f64_floor(-0.5) == -1.0 && f64_floor(7.0) == 7.0 && f64_floor(4503599627370495.5) == 4503599627370495.0;
    let ceils = f64_ceil(2.5) == 3.0 && f64_ceil(-2.5) == -2.0 && f64_ceil(0.5) == 1.0 && f64_ceil(-0.5) == 0.0 && f64_ceil(-7.0) == -7.0 && f64_ceil(4503599627370495.5) == 4503599627370496.0;
    let truncs = f64_trunc(2.5) == 2.0 && f64_trunc(-2.5) == -2.0 && f64_trunc(0.5) == 0.0 && f64_trunc(-0.5) == 0.0 && f64_trunc(-4503599627370495.5) == -4503599627370495.0;
    let magnitudes = f64_abs(-2.5) == 2.5 && f64_abs(2.5) == 2.5 && f64_abs(-0.5) == 0.5;
    if floors && ceils && truncs && magnitudes { 0 } else { 1 }
}
@id("float.roots") fn roots() -> i64 {
    let exact = f64_sqrt(9.0) == 3.0 && f64_sqrt(0.25) == 0.5 && f64_sqrt(1.0) == 1.0 && f64_sqrt(4503599627370496.0) == 67108864.0;
    let rounded = f64_sqrt(2.0) == 1.4142135623730951 && f64_sqrt(0.1) == 0.31622776601683794 && f64_sqrt(3.0) == 1.7320508075688772;
    if exact && rounded { 0 } else { 1 }
}
@id("float.negative_zero") fn negative_zero(value: f64) -> bool { value == 0.0 && 1.0 / value < 0.0 }
@id("float.zeros") fn zeros() -> i64 {
    let kept = negative_zero(f64_sqrt(-0.0)) && negative_zero(f64_floor(-0.0)) && negative_zero(f64_ceil(-0.0)) && negative_zero(f64_trunc(-0.0));
    let made = negative_zero(f64_ceil(-0.5)) && negative_zero(f64_trunc(-0.5));
    let positive = negative_zero(f64_abs(-0.0)) || negative_zero(f64_floor(0.5)) || negative_zero(f64_sqrt(0.0));
    if kept && made && !positive { 0 } else { 1 }
}
@id("float.is_nan") fn is_nan(value: f64) -> bool { value != value }
@id("float.special") fn special() -> i64 {
    let up = 1.0 / 0.0;
    let down = -1.0 / 0.0;
    let nan = 0.0 / 0.0;
    let infinite = f64_sqrt(up) == up && f64_floor(up) == up && f64_floor(down) == down && f64_ceil(up) == up && f64_ceil(down) == down && f64_trunc(up) == up && f64_trunc(down) == down && f64_abs(down) == up;
    let invalid = is_nan(f64_sqrt(-1.0)) && is_nan(f64_sqrt(down)) && is_nan(f64_sqrt(nan));
    let quiet = is_nan(f64_floor(nan)) && is_nan(f64_ceil(nan)) && is_nan(f64_trunc(nan)) && is_nan(f64_abs(nan));
    if infinite && invalid && quiet { 0 } else { 1 }
}
@id("float.loop") fn looped() -> i64 {
    let mut value = 1.0;
    let mut total = 0.0;
    while f64_floor(value) <= 100.0 {
        total = total + f64_sqrt(value * value);
        value = value + 1.0;
        0
    }
    if total == 5050.0 { 0 } else { 1 }
}
@id("float.contract") fn contract(value: f64) -> f64
    requires f64_abs(value) >= 0.0
    ensures result >= 0.0
{ f64_sqrt(f64_abs(value)) }
@id("float.contracted") fn contracted() -> i64 { if contract(-16.0) == 4.0 { 0 } else { 1 } }
@id("app.main") fn main() -> i64 { rounding() + roots() + zeros() + special() }
"#;

const CASES: &[(&str, &str)] = &[
    ("float.rounding", "ok|0"),
    ("float.roots", "ok|0"),
    ("float.zeros", "ok|0"),
    ("float.special", "ok|0"),
    ("float.loop", "ok|0"),
    ("float.contracted", "ok|0"),
];

const NAMES: [&str; 5] = ["sqrt", "floor", "ceil", "trunc", "abs"];

#[test]
fn float_functions_agree_on_all_backends() {
    let graph = graph::to_json(&checked_program(SOURCE)).unwrap();
    for name in NAMES {
        assert!(graph.contains(&format!("\"callee\":\"core.num.f64_{name}\"")));
    }
    parity_cases(SOURCE, CASES, true);
    let aggregate = SOURCE.replace(
        "module test.float_functions;",
        "module test.float_functions;\n@id(\"force.record\") record Force { @id(\"force.field\") value: i64, }",
    );
    parity_cases(&aggregate, CASES, false);
}

/// The generated C helpers, including the integer square root that targets
/// without a known instruction use, against Rust's IEEE-754 operations.
#[test]
fn native_float_helpers_match_ieee_754_bit_for_bit() {
    let mut inputs = vec![
        0.0,
        -0.0,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MAX,
        f64::MIN,
        f64::MIN_POSITIVE,
        f64::from_bits(1),
        f64::from_bits(0x000f_ffff_ffff_ffff),
        f64::from_bits(1.0f64.to_bits() - 1),
        f64::from_bits(1.0f64.to_bits() + 1),
        f64::from_bits(4.0f64.to_bits() - 1),
        4_503_599_627_370_495.5,
        -4_503_599_627_370_495.5,
        4_503_599_627_370_497.0,
    ];
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for _ in 0..1000 {
        inputs.push(f64::from_bits(next()));
        inputs.push(f64::from_bits(next() >> 12));
        // Magnitudes around the integers, where rounding has work to do.
        inputs.push(f64::from_bits(
            (next() & 0x800f_ffff_ffff_ffff) | ((1020 + next() % 58) << 52),
        ));
    }
    inputs.retain(|value| !value.is_nan());
    let mut table = String::new();
    for value in &inputs {
        table.push('{');
        let root = if *value < 0.0 {
            0
        } else {
            value.sqrt().to_bits()
        };
        for bits in [
            value.to_bits(),
            root,
            value.floor().to_bits(),
            value.ceil().to_bits(),
            value.trunc().to_bits(),
            value.abs().to_bits(),
        ] {
            table.push_str(&format!("UINT64_C({bits}),"));
        }
        table.push_str("},\n");
    }
    let generated = semaprax::codegen::emit_c(&checked_program(SOURCE)).unwrap();
    let probe = format!(
        r#"{generated}
static const uint64_t table[][6] = {{
{table}}};
int main(void) {{
  (void)spx_context_init;
  for (size_t i = 0; i < sizeof table / sizeof table[0]; i++) {{
    const double value = spx_f64_of_bits(table[i][0]);
    const double root = spx_f64_sqrt(value);
    if (value < 0.0 ? root == root : spx_f64_to_bits(root) != table[i][1]) {{ printf("sqrt %zu\n", i); return 0; }}
    if (spx_f64_to_bits(spx_f64_floor(value)) != table[i][2]) {{ printf("floor %zu\n", i); return 0; }}
    if (spx_f64_to_bits(spx_f64_ceil(value)) != table[i][3]) {{ printf("ceil %zu\n", i); return 0; }}
    if (spx_f64_to_bits(spx_f64_trunc(value)) != table[i][4]) {{ printf("trunc %zu\n", i); return 0; }}
    if (spx_f64_to_bits(spx_f64_abs(value)) != table[i][5]) {{ printf("abs %zu\n", i); return 0; }}
  }}
  puts("exact");
  return 0;
}}
"#
    );
    let mut fixture = Fixture::new(SOURCE);
    for source in [
        probe.clone(),
        format!("#define SPX_F64_SQRT_PORTABLE 1\n{probe}"),
    ] {
        for optimization in ["-O0", "-O2"] {
            assert_eq!(
                fixture.native(&source, optimization),
                if cfg!(windows) {
                    "exact\r\n"
                } else {
                    "exact\n"
                }
            );
        }
    }
    fixture.cleanup();
}

#[test]
fn float_function_misuse_has_stable_diagnostics() {
    super::assert_refusals(&[
        ("f64_sqrt()", "SPX-T204"),
        ("f64_floor(1.0, 2.0)", "SPX-T204"),
        ("f64_sqrt(4)", "SPX-T205"),
        ("f64_abs(1.0f32)", "SPX-T205"),
        ("f64_trunc<f64>(1.0)", "SPX-T225"),
    ]);
}
