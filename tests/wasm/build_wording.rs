//! A `build` that refuses a program which `check` accepts names the part of the
//! program, its place, and what to write or which target takes it (#3051).

use crate::legacy_web::temporary;
use std::fs;
use std::process::Command;

struct Refusal {
    /// The rest of the module, from line 2.
    source: &'static str,
    build: &'static [&'static str],
    code: &'static str,
    /// The line of the part that the message names; 0 where the emitter chooses
    /// it among the steps of a loop.
    line: usize,
    message: &'static str,
    help: &'static str,
}

const STRINGS: &[&str] = &[
    "--target",
    "web",
    "--profile",
    "internal-strings-v1",
    "--export",
    "app.out",
];
const SCALARS: &[&str] = &["--target", "web", "--export", "app.out"];
const NATIVE: &[&str] = &["--target", "native"];
const WEB: &[&str] = &["--target", "web"];

const YIELDS: &str = r#"@id("app.ask") fn ask(value: i64) -> i64 yields i64 -> i64 {
    yield value
}
@id("app.main") fn main() -> i64 { 0 }
"#;
const RESOURCE: &str = r#"@id("app.token") resource Token { @id("app.token.drop") drop trivial; }
@id("app.pass") fn pass(token: own Token) -> Token {
    let held = token;
    held
}
@id("app.main") fn main() -> i64 { 0 }
"#;
const RUST_IMPORT: &str = r#"@id("app.host") interface Host permits {} {
    @id("app.host.invert")
    import rust fn invert(value: bool) -> bool effects {} failure infallible;
}
@id("app.main") fn main() -> i64 { 0 }
"#;

const REFUSALS: &[Refusal] = &[
    Refusal {
        source: r#"@id("app.main") fn main() -> i64 {
    let words = vec_push<string>(vec_with_capacity<string>(1usize), "a");
    let mut seen = 0;
    for own word in vec_into_iter<string>(words) {
        if string_len(word) == 0 { continue; }
        seen = seen + 1;
        break;
    }
    seen
}
"#,
        build: WEB,
        code: "SPX-W110",
        line: 0,
        message: "in function `main` yet: an owned value has no place",
        help: "no path reaches the end of the body",
    },
    Refusal {
        source: r#"@id("app.size") fn size(values: Vec<i64>) -> i64 { i64_from_usize(vec_len<i64>(values)) }
@id("app.out") fn out() -> i64 { size([1, 2]) }
@id("app.main") fn main() -> i64 { out() }
"#,
        build: STRINGS,
        code: "SPX-W111",
        line: 2,
        message: "function `size` has the parameter `values: ",
        help: "`--profile text-toolkit-v1` takes more",
    },
    Refusal {
        source: r#"@id("app.sum") fn sum(count: i64) -> i64 {
    if count == 0 { 0 } else { count + sum(count - 1) }
}
@id("app.out") fn out() -> i64 { sum(3) }
@id("app.main") fn main() -> i64 { out() }
"#,
        build: STRINGS,
        code: "SPX-W111",
        line: 2,
        message: "function `sum` is recursive",
        help: "write the recursion as a loop",
    },
    Refusal {
        source: r#"@id("app.size") fn size(text: string) -> i64 { string_len(text) }
@id("app.out") fn out() -> i64 { size("abc") }
@id("app.main") fn main() -> i64 { out() }
"#,
        build: SCALARS,
        code: "SPX-W115",
        line: 2,
        message: "which a web export does not take",
        help: "no text crosses this boundary",
    },
    Refusal {
        source: YIELDS,
        build: NATIVE,
        code: "SPX-B116",
        line: 3,
        message: "a native build cannot compile `yield`",
        help: "take the functions with `yields` out of the file",
    },
    Refusal {
        source: YIELDS,
        build: WEB,
        code: "SPX-W126",
        line: 3,
        message: "a Web build cannot compile `yield`",
        help: "take the functions with `yields` out of the file",
    },
    Refusal {
        source: RESOURCE,
        build: NATIVE,
        code: "SPX-B104",
        line: 2,
        message: "resource `Token` cannot be in a native build",
        help: "`--target native-callable --function <id>`",
    },
    Refusal {
        source: RESOURCE,
        build: WEB,
        code: "SPX-W111",
        line: 3,
        message: "a Web build cannot compile function `pass`, which takes or returns a resource",
        help: "without `let` or a call",
    },
    Refusal {
        source: RUST_IMPORT,
        build: NATIVE,
        code: "SPX-B103",
        line: 4,
        message: "`invert` is a Rust import, and a native build cannot link Rust code",
        help: "docs/NATIVE-RUST-INTEROP-V1.md",
    },
    Refusal {
        source: RUST_IMPORT,
        build: WEB,
        code: "SPX-W114",
        line: 4,
        message: "`invert` is a Rust import, and a WebAssembly build cannot link Rust code",
        help: "docs/NATIVE-RUST-INTEROP-V1.md",
    },
];

#[test]
fn a_refused_build_names_the_part_its_place_and_a_way_out() {
    let root = temporary();
    let input = root.join("input.spx");
    let cli = |arguments: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .args(arguments)
            .output()
            .unwrap()
    };
    for (index, case) in REFUSALS.iter().enumerate() {
        fs::write(&input, format!("module app.wording;\n{}", case.source)).unwrap();
        let path = input.to_str().unwrap();
        let checked = cli(&["check", path]);
        assert!(checked.status.success(), "case {index}: {checked:?}");
        let output = root.join(format!("out-{index}"));
        let mut arguments = vec!["build", path];
        arguments.extend(case.build);
        arguments.extend(["-o", output.to_str().unwrap()]);
        let refused = cli(&arguments);
        assert_eq!(refused.status.code(), Some(1), "case {index}: {refused:?}");
        let report = String::from_utf8(refused.stderr).unwrap();
        for part in [case.code, case.message, case.help] {
            assert!(report.contains(part), "case {index}, `{part}`:\n{report}");
        }
        let place = match case.line {
            0 => "input.spx:".to_owned(),
            line => format!("input.spx:{line}:"),
        };
        assert!(
            report.contains(&place),
            "case {index}, `{place}`:\n{report}"
        );
        assert!(!output.exists(), "case {index}");
    }
    fs::remove_dir_all(&root).unwrap();
}
