//! `check <file> --contract-verdict` over loop invariants (#3073).
use super::*;
use serde_json::Value;

const MAIN: &str = "@id(\"p.main\")\nfn main() -> i64 { 0 }\n";

const SUM: &str = r#"@id("p.sum")
fn sum(n: i64) -> i64
    requires n >= 0 && n <= 1000
    ensures result == n * (n - 1) / 2
{
    let mut i = 0;
    let mut s = 0;
    while i < n invariant s == i * (i - 1) / 2 invariant i <= n decreases n - i {
        s += i;
        i += 1;
    }
    s
}
"#;

struct Verdict(Value);

impl Verdict {
    fn of(source: &str) -> Self {
        let root = fixture();
        fs::write(root.join("loops.spx"), format!("module p.loops;\n{source}")).unwrap();
        let output = cli(&root, &["loops.spx", "--contract-verdict", "--json"]);
        fs::remove_dir_all(root).unwrap();
        let text = String::from_utf8(output.stdout).unwrap();
        Self(serde_json::from_str(&text).unwrap_or_else(|error| panic!("{error}: {text}")))
    }

    /// The status and the evidence of a clause of the only checked function.
    fn row(&self, phase: &str, index: usize) -> (String, String) {
        let rows = self.0["clauses"].as_array().unwrap();
        let row = rows
            .iter()
            .find(|row| row["phase"] == phase && row["index"] == index)
            .unwrap_or_else(|| panic!("{phase}[{index}]: {rows:?}"));
        let text = |key: &str| row[key].as_str().unwrap().to_owned();
        (text("status"), text("evidence"))
    }

    fn expect(&self, phase: &str, index: usize, status: &str, evidence: &str) {
        let (found, text) = self.row(phase, index);
        assert!(
            found == status && text.contains(evidence),
            "{phase}[{index}]: {found}: {text}"
        );
    }

    /// Every invariant and every `ensures` is proved.
    fn proved(&self, evidence: &str) {
        for row in self.0["clauses"].as_array().unwrap() {
            if row["phase"] != "requires" {
                assert_eq!(row["status"], "proved_statically", "{row}");
                assert!(
                    row["evidence"].as_str().unwrap().contains(evidence),
                    "{row}"
                );
            }
        }
    }
}

#[test]
fn a_fitting_invariant_proves_the_sum() {
    let verdict = Verdict::of(&format!("{SUM}{MAIN}"));
    verdict.proved("no operation stops the run and every loop ends, by its `decreases`");
    verdict.expect("loop_invariant", 1, "proved_statically", "after every pass");
    let sites = &verdict.0["sites"];
    assert_eq!(sites["guarded"], 0);
    assert_eq!(sites["refuted"], 0);

    // Without a measure the proof is partial, and says so.
    let verdict = Verdict::of(&format!("{}{MAIN}", SUM.replace(" decreases n - i", "")));
    verdict.proved("it is not shown that every loop ends");
    let source = SUM.replace("decreases n - i", "decreases n");
    let verdict = Verdict::of(&format!("{source}{MAIN}"));
    verdict.proved("it is not shown that every loop ends");
}

#[test]
fn a_step_that_is_not_shown_is_named() {
    let verdict = |from: &str, to: &str| {
        assert!(SUM.contains(from));
        Verdict::of(&format!("{}{MAIN}", SUM.replace(from, to)))
    };
    // A sum of a million numbers and more leaves `i64`.
    let open = verdict(" && n <= 1000", "");
    for (phase, index) in [("ensures", 0), ("loop_invariant", 0)] {
        let (status, text) = open.row(phase, index);
        assert_ne!(status, "proved_statically", "{text}");
        assert!(text.contains("is not shown to fit `i64`"), "{text}");
    }
    let pass = verdict("invariant s == i * (i - 1)", "invariant s == i * (i + 1)");
    let text = "no proof: one pass is not shown to keep the loop invariant (line 9)";
    pass.expect("loop_invariant", 0, "not_checked", text);
    assert_ne!(pass.row("ensures", 0).0, "proved_statically");
    let entry = verdict("invariant i <= n", "invariant i > 0");
    let text = "makes this loop invariant false at entry; to reproduce, call `sum(";
    entry.expect("loop_invariant", 1, "counterexample", text);

    let called = SUM.replace("invariant i <= n", "invariant i <= 2");
    let main = MAIN.replace("{ 0 }", "{ sum(5) }");
    let verdict = Verdict::of(&format!("{called}{main}"));
    let text = "false after a pass when main ran";
    verdict.expect("loop_invariant", 1, "counterexample", text);

    // True invariants that say too little about the result.
    let weak = format!(
        r#"@id("p.twice")
fn twice(n: i64) -> i64
    requires n >= 0 && n <= 1000
    ensures result == 2 * n
{{
    let mut i = 0;
    let mut s = 0;
    while i < n invariant s <= 2 * i invariant i <= n decreases n - i {{ s += 2; i += 1; }}
    s
}}
{MAIN}"#
    );
    let verdict = Verdict::of(&weak);
    verdict.expect("loop_invariant", 0, "proved_statically", "every loop ends");
    let text = "no proof: this is not shown where the function returns";
    verdict.expect("ensures", 0, "run_time", text);
    let verdict = Verdict::of(&weak.replace("s <= 2 * i", "s == 2 * i"));
    verdict.proved("every loop ends");
}

#[test]
fn every_way_out_of_a_pass_is_read() {
    let source = |ways: &str| {
        format!(
            r#"@id("p.ways")
fn ways(n: i64, k: i64) -> i64
    requires n >= 0 && n <= 100
    ensures result >= 0
{{
    let mut i = 0;
    let mut s = 0;
    while i < n invariant s >= 0 invariant s <= i && i <= n decreases n - i {{
        i += 1;
        {ways}
        s += 1;
    }}
    s
}}
{MAIN}"#
        )
    };
    let all = "if i == k { return i; } if i == 7 { continue; } if i == 9 { s = i; break; }";
    Verdict::of(&source(all)).proved("every loop ends");
    let verdict = Verdict::of(&source("if i == k { return 0 - i; }"));
    assert_ne!(verdict.row("ensures", 0).0, "proved_statically");
    verdict.expect("loop_invariant", 0, "proved_statically", "");
    let verdict = Verdict::of(&source("if i == k { s = 0 - 1; break; }"));
    assert_ne!(verdict.row("ensures", 0).0, "proved_statically");
    verdict.expect("loop_invariant", 0, "proved_statically", "");
    let verdict = Verdict::of(&source("if i == k { s = 0 - 1; continue; }"));
    assert_ne!(verdict.row("ensures", 0).0, "proved_statically");
    assert!(verdict
        .row("loop_invariant", 0)
        .1
        .contains("one pass is not shown"));
}

#[test]
fn indexes_divisors_and_callees_are_part_of_the_proof() {
    let largest = format!(
        r#"@id("p.larger")
fn larger(a: i64, b: i64) -> i64 {{ if a > b {{ a }} else {{ b }} }}
@id("p.largest")
fn largest(xs: borrow Vec<i64>) -> i64
    ensures result >= 0
{{
    let mut i = 0usize;
    let mut best = 0;
    while i < xs.len() invariant best >= 0 {{
        best = larger(best, xs[i]);
        i += 1usize;
    }}
    best
}}
{MAIN}"#
    );
    Verdict::of(&largest).proved("no operation stops the run");
    let verdict = Verdict::of(&largest.replace("i < xs.len()", "i <= xs.len()"));
    let (status, text) = verdict.row("loop_invariant", 0);
    assert_ne!(status, "proved_statically");
    assert!(
        text.contains("the index in line 11 is not shown to be inside the list"),
        "{text}"
    );

    let divided = format!(
        r#"@id("p.divided")
fn divided(a: i64, b: i64) -> i64
    requires a >= 0 && b >= 1
    ensures result * b <= a
{{
    let mut q = 0;
    let mut r = a;
    while r >= b invariant a == q * b + r invariant r >= 0 decreases r {{
        r -= b;
        q += 1;
    }}
    q
}}
{MAIN}"#
    );
    Verdict::of(&divided).proved("every loop ends");
    let verdict = Verdict::of(&divided.replace("b >= 1", "b >= 0"));
    let (status, text) = verdict.row("loop_invariant", 0);
    assert_ne!(status, "proved_statically");
    assert!(
        text.contains("the result in line 11 is not shown to fit `i64`"),
        "{text}"
    );
}
