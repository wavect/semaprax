//! `std.simhash` against an independent implementation on every engine, plus
//! error counts and cost on a small labeled corpus.
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use semaprax::{codegen, format, parse, project, wasm};

use super::{interpreter_i64, run_and_capture_i64};

const COMPILER_STACK_BYTES: usize = 16 * 1024 * 1024;
const EXAMPLE_THRESHOLD: u32 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Expected {
    status: i64,
    tokens: i64,
    bits: u64,
}

/// Scheme 1 written from its table in the package README: native wrapping
/// arithmetic, scalar-based splitting and one signed score per bit, unlike the
/// packed counters and split multiplication of the package.
fn oracle(text: &str) -> Expected {
    let refused = |status| Expected {
        status,
        tokens: 0,
        bits: 0,
    };
    if text.len() > 32_768 {
        return refused(2);
    }
    let tokens = text
        .split(|scalar: char| scalar.is_ascii() && !scalar.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>();
    if tokens.is_empty() {
        return refused(1);
    }
    if tokens.len() > 4_096 {
        return refused(3);
    }
    let mut scores = [0_i64; 64];
    for token in &tokens {
        let hash = finish(fnv1a(token.as_bytes()));
        for (bit, score) in scores.iter_mut().enumerate() {
            *score += if hash >> bit & 1 == 1 { 1 } else { -1 };
        }
    }
    let bits = scores
        .iter()
        .enumerate()
        .filter(|(_, score)| **score > 0)
        .fold(0_u64, |bits, (bit, _)| bits | 1 << bit);
    Expected {
        status: 0,
        tokens: i64::try_from(tokens.len()).unwrap(),
        bits,
    }
}

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

fn finish(mut hash: u64) -> u64 {
    hash = (hash ^ hash >> 32).wrapping_mul(0x0000_0100_0000_01b3);
    hash = (hash ^ hash >> 29).wrapping_mul(0x0000_0100_0000_01b3);
    hash ^ hash >> 32
}

/// `(is a repeat, left, right)`. Labels follow meaning, so the reordered pair is
/// distinct although its tokens are equal, and the paraphrase is a repeat.
const CORPUS: [(bool, &str, &str); 12] = [
    (true, "The quarterly report is ready for review by the finance team.", "the quarterly report is ready for review by the FINANCE team"),
    (true, "Server db-7 restarted at 04:12 after the kernel update and all replicas caught up within two minutes.", "Server db-7 restarted at 04:12 after the kernel update and all replicas caught up within three minutes."),
    (true, "Please submit your travel receipts before Friday so that accounting can close the month on time.", "Reminder: please submit your travel receipts before Friday so that accounting can close the month on time."),
    (true, "Le café près de la gare ouvre à sept heures et ferme à minuit tous les jours sauf le dimanche.", "Le café près de la gare ouvre à sept heures et ferme à minuit, tous les jours sauf le dimanche !"),
    (true, "The library closes early on public holidays and reopens the next morning at nine.", "The library closes early on public holidays and reopens the following morning at nine."),
    (true, "Our office will be shut on Monday for maintenance.", "Because of repairs, nobody can enter the building at the start of next week."),
    (false, "The cat chased the dog across the yard.", "The dog chased the cat across the yard."),
    (false, "Payment of 120 euros was received for order 5531.", "Payment of 950 euros was refused for order 8816."),
    (false, "Mix the flour with two eggs and leave the dough to rest overnight.", "The committee postponed its vote until the auditors publish their findings."),
    (false, "Trains to the coast are delayed by snow this evening.", "Flights to the islands are cancelled because of fog tomorrow."),
    (false, "Patients should take one tablet twice a day with food.", "Patients should not take this tablet with food or alcohol."),
    (false, "東京の天気は晴れです。", "大阪の会議は中止です。"),
];

fn literal(text: &str) -> String {
    assert!(!text.contains(['"', '\\']) && !text.chars().any(char::is_control));
    format!("str\"{text}\"")
}

/// One function per case. It returns 0, or the case number when the package
/// disagrees with the oracle.
struct Program {
    functions: String,
    cases: usize,
}

impl Program {
    fn new() -> Self {
        Self {
            functions: String::new(),
            cases: 0,
        }
    }

    fn case(&mut self, body: &str, condition: &str) {
        let index = self.cases;
        self.cases += 1;
        self.functions.push_str(&format!(
            "@id(\"consumer.case_{index}\")\nfn case_{index}() -> i64\n{{\n{body}    if {condition} {{ 0 }} else {{ {} }}\n}}\n\n",
            index + 1
        ));
    }

    fn vector(&mut self, text: &str) {
        let expected = oracle(text);
        self.case(
            &format!(
                "    let text = {};\n    let data = str_as_bytes(text);\n    let found = compute(data);\n",
                literal(text)
            ),
            &format!(
                "found.scheme == 1 && found.status == {} && found.tokens == {} && found.bits == {}",
                expected.status, expected.tokens, expected.bits as i64
            ),
        );
    }

    fn pair(&mut self, left: &str, right: &str) {
        let (a, b) = (oracle(left), oracle(right));
        assert_eq!((a.status, b.status), (0, 0));
        let distance = (a.bits ^ b.bits).count_ones();
        let refusal = if distance <= EXAMPLE_THRESHOLD {
            ""
        } else {
            "!"
        };
        self.case(
            &format!(
                "    let left_text = {};\n    let right_text = {};\n    let left = compute(str_as_bytes(left_text));\n    let right = compute(str_as_bytes(right_text));\n",
                literal(left),
                literal(right)
            ),
            &format!(
                "left.bits == {} && right.bits == {} && distance(left.bits, right.bits) == {distance} && {refusal}likely_repeat(left, right, {EXAMPLE_THRESHOLD})",
                a.bits as i64, b.bits as i64
            ),
        );
    }

    fn source(&self) -> String {
        let calls = (0..self.cases)
            .map(|index| format!("case_{index}()"))
            .collect::<Vec<_>>()
            .join(" + ");
        format!(
            "{}{}@id(\"consumer.simhash.main\")\nfn main() -> i64\n{{\n    {calls}\n}}\n",
            header(true),
            self.functions
        )
    }
}

fn header(pairs: bool) -> String {
    let mut text = String::from(
        "module consumer.simhash;\nuse type @id(\"std.simhash.fingerprint\") from std.simhash as Fingerprint;\nuse function @id(\"std.simhash.compute\") from std.simhash as compute;\n",
    );
    if pairs {
        text.push_str("use function @id(\"std.simhash.distance\") from std.simhash as distance;\nuse function @id(\"std.simhash.likely_repeat\") from std.simhash as likely_repeat;\n");
    }
    text.push('\n');
    text
}

fn write_project(directory: &Path, source: &str) {
    std::fs::create_dir_all(directory.join("src")).unwrap();
    std::fs::write(
        directory.join("semaprax.toml"),
        "schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"simhash-consumer\"\nversion = \"0.1.0\"\nprofile = \"owned-data-api.v1\"\n\n[modules]\nentry = \"consumer.simhash\"\nsources = [\"src/app.spx\", \"src/tests.spx\"]\ntests = [\"consumer.tests\"]\n\n[exports]\nweb = []\n\n[dependencies]\nstd.simhash = \"=0.1.0\"\n",
    )
    .unwrap();
    for (name, text) in [
        ("app.spx", source),
        (
            "tests.spx",
            "module consumer.tests;\n\n@id(\"consumer.tests.main\")\nfn main() -> i64\n{\n    0\n}\n",
        ),
    ] {
        let program =
            parse(text, name).unwrap_or_else(|errors| panic!("{name} did not parse: {errors:?}"));
        std::fs::write(directory.join("src").join(name), format::canonical(&program)).unwrap();
    }
}

fn run_wasm(directory: &Path, bytes: &[u8], expected: i64) {
    std::fs::write(directory.join("app.wasm"), bytes).unwrap();
    std::fs::write(
        directory.join("app.mjs"),
        super::wasm_host::wasm_conformance_js("app.wasm", 4096, expected, None),
    )
    .unwrap();
    let output = Command::new("node")
        .arg("app.mjs")
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "Core Wasm disagrees: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Runs `source` on the interpreter, native C11 and Core Wasm, requires
/// `expected` from each, and returns the interpreter steps.
fn run_everywhere(label: &str, source: &str, expected: i64) -> usize {
    let directory = super::temporary(label);
    write_project(&directory, source);
    let mut steps = 0;
    project::with_authenticated_project(&directory.join("semaprax.toml"), |snapshot| {
        snapshot.check()?;
        let options = project::ProjectExecutionOptions {
            max_steps: semaprax::interpreter::MAX_STEPS_LIMIT,
            ..Default::default()
        };
        let execution = snapshot.execute_entry(&options)?;
        assert_eq!(
            interpreter_i64(execution.outcome(), label),
            expected,
            "{label}: interpreter"
        );
        steps = execution.steps_used();
        let c = codegen::emit_hir_c(snapshot.entry_program()).map_err(|error| vec![error])?;
        for optimization in ["-O0", "-O2"] {
            let binary = directory.join(format!("app{optimization}"));
            super::compile_c(&c, &binary, optimization);
            assert_eq!(
                run_and_capture_i64(&binary),
                expected,
                "{label}: native {optimization}"
            );
        }
        let bytes =
            wasm::emit_resolved_module(snapshot.entry_program()).map_err(|error| vec![error])?;
        run_wasm(&directory, &bytes, expected);
        Ok(())
    })
    .unwrap();
    let _ = std::fs::remove_dir_all(directory);
    steps
}

fn on_compiler_stack(run: fn()) {
    std::thread::Builder::new()
        .stack_size(COMPILER_STACK_BYTES)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap_or_else(|payload| std::panic::resume_unwind(payload));
}

#[test]
fn simhash_executes_on_all_three_backends() {
    super::run_examples_and_conformance(
        super::packages()
            .into_iter()
            .filter(|package| package.module == "std.simhash")
            .collect(),
    );
}

#[test]
fn simhash_oracle_reproduces_published_fnv_vectors() {
    // Published FNV-1a 64 vectors anchor the part of the scheme that has them.
    for (text, expected) in [
        ("", 0xcbf2_9ce4_8422_2325),
        ("a", 0xaf63_dc4c_8601_ec8c),
        ("foobar", 0x8594_4171_f739_67e8),
    ] {
        assert_eq!(fnv1a(text.as_bytes()), expected, "{text}");
    }
}

#[test]
fn simhash_matches_an_independent_implementation_on_every_engine() {
    on_compiler_stack(|| {
        let high = (0..)
            .map(|index| format!("token{index}"))
            .find(|token| oracle(token).bits >> 63 == 1)
            .unwrap();
        let clear = (0..)
            .map(|index| format!("token{index}"))
            .find(|token| oracle(token).bits >> 63 == 0)
            .unwrap();
        let over_tokens = "a ".repeat(4_097);
        let over_bytes = "a".repeat(32_769);
        assert_eq!(oracle(&over_tokens).status, 3);
        assert_eq!(oracle(&over_bytes).status, 2);

        let mut program = Program::new();
        for text in [
            "",
            " .,:;!?-_ ",
            "a",
            "a b",
            "b a",
            "a b c",
            "repeat repeat repeat once",
            "Mixed CASE mixed case",
            "@ [ ` { / : 0 9 A Z a z",
            "É é",
            "\u{e9}",
            "e\u{301}",
            "naïve café",
            "東京 大阪 🦀",
            "no\u{a0}break",
            high.as_str(),
            clear.as_str(),
            over_tokens.as_str(),
            over_bytes.as_str(),
        ] {
            program.vector(text);
        }
        program.pair(&high, &clear);
        program.pair("alpha beta gamma", "Gamma, alpha: BETA!");
        run_everywhere("simhash-vectors", &program.source(), 0);
    });
}

#[test]
fn simhash_labeled_corpus_reports_errors_and_cost() {
    on_compiler_stack(|| {
        let mut program = Program::new();
        for (_, left, right) in CORPUS {
            program.pair(left, right);
        }
        let steps = run_everywhere("simhash-corpus", &program.source(), 0);
        println!("simhash corpus: 12 pairs, 24 fingerprints, {steps} interpreter steps");

        let distances =
            CORPUS.map(|(_, left, right)| (oracle(left).bits ^ oracle(right).bits).count_ones());
        for ((repeat, left, _), distance) in CORPUS.iter().zip(distances) {
            println!("simhash distance {distance:>2} repeat={repeat}: {left}");
        }
        for threshold in [3, 6, 10, 16] {
            let count = |label: bool, matched: bool| {
                CORPUS
                    .iter()
                    .zip(distances)
                    .filter(|((repeat, _, _), distance)| {
                        *repeat == label && (*distance <= threshold) == matched
                    })
                    .count()
            };
            println!(
                "simhash threshold {threshold}: matches={} false_positives={} misses={} rejected={}",
                count(true, true),
                count(false, true),
                count(true, false),
                count(false, false)
            );
            // Equal token multisets match at every threshold, whatever the
            // label: formatting-only repeats are found and the reordered
            // sentence is the documented false positive.
            assert!(count(true, true) >= 2 && count(false, true) >= 1);
        }

        // 4,096 tokens in exactly 32,768 bytes: both limits are inclusive.
        let largest = (0..4_096)
            .map(|index| format!("{index:07} "))
            .collect::<String>();
        let expected = oracle(&largest);
        assert_eq!((largest.len(), expected.status), (32_768, 0));
        let source = |rounds: usize| {
            format!(
                "{}@id(\"consumer.simhash.main\")\nfn main() -> i64\n{{\n    let text = {};\n    let data = str_as_bytes(text);\n    let mut bits = 0;\n    let mut round = 0;\n    while round < {rounds} {{\n        let found = compute(data);\n        bits = found.bits;\n        round = round + 1;\n        0\n    }}\n    bits\n}}\n",
                header(false),
                literal(&largest)
            )
        };
        let steps = run_everywhere("simhash-largest", &source(1), expected.bits as i64);
        println!("simhash 32768 bytes, 4096 tokens: {steps} interpreter steps");

        let directory = super::temporary("simhash-timing");
        write_project(&directory, &source(200));
        project::with_authenticated_project(&directory.join("semaprax.toml"), |snapshot| {
            let c = codegen::emit_hir_c(snapshot.entry_program()).map_err(|error| vec![error])?;
            let binary = directory.join("timing");
            super::compile_c(&c, &binary, "-O2");
            let started = Instant::now();
            assert_eq!(run_and_capture_i64(&binary), expected.bits as i64);
            println!(
                "simhash native -O2: 200 fingerprints of 32768 bytes in {:?}, process start included",
                started.elapsed()
            );
            Ok(())
        })
        .unwrap();
        let _ = std::fs::remove_dir_all(directory);
    });
}
