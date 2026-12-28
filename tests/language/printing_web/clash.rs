//! A provided function never calls a function of the file (`SPX-S113`,
//! `docs/TEXT-TOOLKIT-V1.md`, split and lines).

use super::basics::everywhere;
use super::printing;
use semaprax::{diagnostic::Diagnostic, format, formatted, parse};
use std::path::Path;

/// `declaration` before `main`, whose lines are `body`.
fn with(declaration: &str, body: &str) -> String {
    let main = printing(&format!("{body}\n    0"));
    let at = main.find("@id(").unwrap();
    format!("{}{declaration}\n{}", &main[..at], &main[at..])
}

fn refused(source: &str) -> Diagnostic {
    let error = parse(source, Path::new("clash.spx")).unwrap_err();
    assert_eq!(error.code, "SPX-S113", "{error}\n{source}");
    error
}

/// `f64_exp(2.0)` was `2.0` with this declaration.
const SUM: &str =
    "@id(\"own.sum\")\nfn f64_exp_sum(value: f64, low: f64) -> f64\n{\n    value + low\n}\n";

#[test]
fn a_helper_of_a_provided_function_is_refused() {
    for (body, root) in [
        ("    let x = f64_exp(2.0);", "f64_exp"),
        ("    let y = 2.0;\n    let x = y.exp();", "f64_exp"),
        ("    let x = f64_pow(2.0, 0.5);", "f64_pow"),
        ("    let x = f64_tanh(2.0);", "f64_tanh"),
    ] {
        let source = with(SUM, body);
        let error = refused(&source);
        assert!(
            error.message.contains(&format!("the provided `{root}`")),
            "{error}"
        );
        let help = error.help.as_deref().unwrap();
        assert!(help.contains("own_f64_exp_sum"), "{help}");
        let span = error.span.unwrap();
        assert_eq!(&source[span.start..span.end], "f64_exp_sum");
    }
    // Two calls away, with the parameters of another meaning.
    let far = "@id(\"own.lost\")\nfn f64_product_error(text: string) -> i64\n{\n    7\n}\n";
    let error = refused(&with(
        far,
        "    let v: Vec<f64> = [1.0, 2.0];\n    let x = v.stddev();",
    ));
    assert!(error.message.contains("`vec_stddev_f64`"), "{error}");
}

#[test]
fn an_imported_helper_is_refused() {
    let source = with(SUM, "    let x = f64_exp(2.0);").replacen(SUM, "", 1);
    let line = source.find('\n').unwrap() + 1;
    let import = "use function @id(\"other.sum\") from other.sums as f64_exp_sum;\n";
    refused(&format!("{}{import}{}", &source[..line], &source[line..]));
}

#[test]
fn the_name_is_free_without_the_provided_function() {
    everywhere(
        &with(
            SUM,
            "    println(string_format(\"{:.1}\", f64_exp_sum(2.0, 1.0)));",
        ),
        "3.0\n",
    );
    // A local name is no function.
    everywhere(
        &printing("    let f64_exp_sum = 2.0;\n    println(string_format(\"{:.4}\", f64_exp(f64_exp_sum)));\n    0"),
        "7.3891\n",
    );
}

/// The file's own meaning holds for the file's calls only.
#[test]
fn an_offered_name_keeps_both_meanings() {
    let own = "@id(\"own.mean\")\nfn vec_mean_f64(values: borrow Vec<f64>) -> f64\n{\n    0.0\n}\n\n@id(\"own.angle\")\nfn f64_atan2(y: f64, x: f64) -> f64\n{\n    9.0\n}\n";
    let source = with(
        own,
        "    let v: Vec<f64> = [1.0, 2.0, 4.0];\n    println(string_format(\"{:.4} {:.1}\", vec_variance_f64(v), vec_mean_f64(v)));\n    println(string_format(\"{:.4} {:.1}\", f64_atan(1.0), f64_atan2(1.0, 1.0)));",
    );
    everywhere(&source, "2.3333 0.0\n0.7854 9.0\n");
    let short = formatted(&source, Path::new("clash.spx")).unwrap();
    assert_eq!(short.matches("\nfn ").count(), 3, "{short}");
}

/// The canonical text of a program holds the helpers. A call added to it uses
/// them when their text is unchanged.
#[test]
fn an_unchanged_helper_in_the_file_is_the_provided_one() {
    let path = Path::new("clash.spx");
    let source = printing("    println(string_format(\"{:.4}\", f64_exp(2.0)));\n    0");
    let full = format::canonical(&parse(&source, path).unwrap());
    assert!(full.contains("fn f64_exp_sum("), "{full}");
    let more = full.replacen("f64_exp(2.0)", "f64_exp(2.0) + f64_cosh(0.0)", 1);
    assert_ne!(more, full);
    everywhere(&more, "8.3891\n");
    let changed = more.replacen("value > 710.0", "value > 1.0", 1);
    assert_ne!(changed, more);
    refused(&changed);
    // The helper unchanged, and the one that it calls not.
    let below = more.replacen("let part = sum - a", "let part = sum - b", 1);
    assert_ne!(below, more);
    refused(&below);
}
