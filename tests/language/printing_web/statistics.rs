//! The statistics of a vector (#3025): the same bits on the interpreter, native
//! C11 and the default web package.
//!
//! The rows hold the elements, a share, and the mean, median, quantile, variance
//! and standard deviation that every engine gives. Each was compared with exact
//! rational arithmetic, within the bounds of `docs/NUMERIC-FUNCTIONS-V1.md`.

use super::basics::everywhere;
use super::{engines, printing, run};
use semaprax::{format, formatted, parse};
use std::path::Path;

const ROWS: &[(&str, &str, [&str; 5])] = &[
    (
        "0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1",
        "0.9",
        ["0.1", "0.1", "0.1", "0.0", "0.0"],
    ),
    (
        "2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0",
        "0.25",
        ["5.0", "4.5", "4.0", "4.571428571428571", "2.138089935299395"],
    ),
    (
        "1.0e16, 1.0, -1.0e16",
        "0.75",
        ["0.3333333333333333", "1.0", "5000000000000000.0", "1.0e32", "1.0e16"],
    ),
    (
        "3.5, 1.25",
        "0.1",
        ["2.375", "2.375", "1.475", "2.53125", "1.590990257669732"],
    ),
    (
        "36.99551665480792, 60.39200385961945, 62.572030410805404, 6.552885923981311, 1.3167991554874137, 83.746908209646, 25.935401432800763",
        "0.25",
        ["39.64450652102118", "36.99551665480792", "16.244143678391037", "943.3628412506969", "30.71421236578755"],
    ),
    (
        "234.33, 995.64, 470.26, 836.46, 476.35, 639.07, 150.62",
        "0.95",
        ["543.2471428571429", "476.35", "947.886", "93200.55365714285", "305.2876572302635"],
    ),
    (
        "-1.3322831645911484, -1.5085141271610722, -1.6269127299570283, -0.23865285544380352, -0.17242544785211128, -0.3203377073792124, 0.06912764471505721",
        "0.95",
        ["-0.7328569125241884", "-0.3203377073792124", "-0.0033382830550935036", "0.5219940253772781", "0.7224915400039492"],
    ),
    (
        "1.6999017789278068e-5, 5.549860095403348e-12, 592452706.0793244, 0.22180847093449557, 178555.88868369383, 1234545799.4872353, 137755.0747198418",
        "0.9",
        ["261044973.8216841", "137755.0747198418", "849289943.4424889", "2.3301537372133517e17", "482716659.87547517"],
    ),
    (
        "1000000000.0009211, 1000000000.0003949, 1000000000.000801, 1000000000.0004447, 1000000000.0009356, 1000000000.0008788, 1000000000.0000975",
        "0.9",
        ["1000000000.0006391", "1000000000.000801", "1000000000.0009269", "1.0697155516936618e-7", "0.00032706506259361635"],
    ),
    (
        "1.3163438379439278, 1.316343837943928, 1.3163438379439278, 1.3163438379439278, 1.316343837943928, 1.3163438379439278, 1.316343837943928",
        "0.25",
        ["1.3163438379439278", "1.3163438379439278", "1.3163438379439278", "1.4086801878946639e-32", "1.18687833744435e-16"],
    ),
    (
        "59.778587226005826, 105.20661107305223, 23311.55688342428, -357777968.29764134, -58449.51178535615, 141641571124.27646, -135396.82616589396",
        "0.25",
        ["20183374683.74042", "59.778587226005826", "-96923.16897562506", "2.8684803967134304e21", "53558196354.18495"],
    ),
];

#[test]
fn every_engine_gives_the_same_bits() {
    let mut body = "    let mut wrong = 0;\n".to_owned();
    for (index, (elements, share, wanted)) in ROWS.iter().enumerate() {
        let quantile = format!("quantile({share})");
        let calls = ["mean()", "median()", &quantile, "variance()", "stddev()"];
        body += &format!("    let v{index}: Vec<f64> = [{elements}];\n");
        for (call, value) in calls.iter().zip(wanted) {
            body += &format!("    if v{index}.{call} != {value} {{ wrong += 1; }}\n");
        }
    }
    body += "    println(string_from_i64(wrong));\n    0";
    everywhere(&printing(&body), "0\n");
}

#[test]
fn nan_infinity_and_the_ends() {
    everywhere(
        &printing(
            r#"    let inf = 1.0 / 0.0;
    let nan = 0.0 / 0.0;
    let a: Vec<f64> = [1.0, nan, 3.0];
    println(string_format("{} {} {}", a.mean() != a.mean(), a.median() != a.median(), a.quantile(0.0) != a.quantile(0.0)));
    println(string_format("{} {} {}", a.stddev() != a.stddev(), a.min() != a.min(), a.max() != a.max()));
    let b: Vec<f64> = [1.0, inf, 3.0];
    println(string_format("{} {} {}", b.mean() == inf, b.median() == 3.0, b.variance() != b.variance()));
    let c: Vec<f64> = [1.0e308, 1.5e308];
    println(string_format("{} {} {}", c.mean() == inf, c.median() == 1.25e308, c.stddev() == inf));
    let d: Vec<f64> = [7.5];
    println(string_format("{} {} {}", d.mean() == 7.5, d.median() == 7.5, d.quantile(1.0) == 7.5));
    let e: Vec<f64> = [3.0, 1.0, 2.0, 4.0];
    println(string_format("{} {} {}", e.quantile(0.0) == 1.0, e.quantile(1.0) == 4.0, e.quantile(0.25) == 1.75));
    println(string_format("{} {} {}", e.min() == 1.0, e.max() == 4.0, e[0] == 3.0));
    let g: Vec<i64> = [3, -1, 9];
    println(string_format("{} {}", g.min(), g.max()));
    0"#,
        ),
        &("true true true\n".repeat(7) + "-1 9\n"),
    );
}

#[test]
fn too_few_elements_and_a_share_outside_the_range_fail_the_contract() {
    for call in [
        "none.mean()",
        "none.median()",
        "none.quantile(0.5)",
        "none.min()",
        "none.max()",
        "one.variance()",
        "one.stddev()",
        "one.quantile(1.5)",
        "one.quantile(-0.1)",
        "one.quantile(0.0 / 0.0)",
    ] {
        let source = printing(&format!(
            "    let none: Vec<f64> = [];\n    let one: Vec<f64> = [2.0];\n    let x = {call};\n    println(string_format(\"{{}} {{}} {{}}\", x, none.len(), one.len()));\n    0"
        ));
        for native in engines() {
            let (code, stdout, stderr) = run(&source, native);
            assert_ne!(code, Some(0), "native={native} {call}");
            assert_eq!(stdout, "", "native={native} {call}");
            assert!(stderr.contains("contract: requires "), "{call}: {stderr}");
        }
    }
}

#[test]
fn the_methods_are_the_functions_and_fmt_leaves_them_out() {
    let path = Path::new("statistics.spx");
    let source = printing(
        "    let v: Vec<f64> = [4.0, 1.0, 2.5];\n    let x = v.mean() + v.quantile(0.9) + v.stddev() + v.max();\n    let y = vec_mean_f64(v) + vec_quantile_f64(v, 0.9) + vec_stddev_f64(v) + vec_max_f64(v);\n    println(string_format(\"{}\", x == y));\n    0",
    );
    everywhere(&source, "true\n");
    let full = format::canonical(&parse(&source, path).unwrap());
    // The forms that `fmt` writes back show on the text with everything: the
    // lines of a file stay as the file has them (`kept_lines`).
    let short = formatted(&full, path).unwrap();
    assert!(full.contains("fn vec_variance_f64("), "{full}");
    assert_eq!(short.matches("\nfn ").count(), 1, "{short}");
    let kept = formatted(&source, path).unwrap();
    assert_eq!(format::canonical(&parse(&kept, path).unwrap()), full);
    assert_eq!(formatted(&kept, path).unwrap(), kept);
}
