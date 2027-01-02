//! The native verified-source handoff keeps the ordinary emitter's checks.
use semaprax::{codegen, parse, verify::VerifiedSource};

const PURE: &str = r#"module handoff.pure;
@id("app.main") fn main() -> i64 { 40 + 2 }
"#;
const PRINT: &str = r#"module handoff.printing;
@id("app.main") fn main() -> i64 { println("checked"); 0 }
"#;
const OWN: &str = r#"module handoff.owning;
@id("owning.checksum") fn checksum(payload: own Bytes) -> i64 { 42 }
@id("app.main") fn main() -> i64 {
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { checksum(payload) };
    clo()
}
"#;
const PROTOCOL: &str = r#"module handoff.protocol;
@id("geometry.point") record Point { @id("geometry.point.x") x: i64, }
@id("geometry.read-x") protocol ReadX { @id("geometry.read-x.get") fn get(self: Self) -> i64; }
@id("geometry.point.read-x") impl "geometry.read-x" for "geometry.point" { "geometry.read-x.get" = "geometry.point.get"; }
@id("geometry.point.get") fn get(point: Point) -> i64 { point.x }
@id("geometry.total") fn total<T: ReadX>(a: T, b: T) -> i64 { a.get() + b.get() }
@id("app.main") fn main() -> i64 { total<Point>(Point { x: 4 }, Point { x: 7 }) }
"#;

const ARGUMENT_READ: &str = "spx_host_arg_utf8_v1(";
const CALL: &str = r#"module small.call;
@id("small.combine") fn combine(left: i64, right: i64) -> i64 { left + right }
@id("app.main") fn main() -> i64 { println("{}", combine(1, 1000)); 0 }
"#;

fn command_c(source: &str) -> (String, String) {
    let checked = VerifiedSource::check(parse(source, "small.spx").unwrap()).unwrap();
    (
        codegen::emit_verified_c_with_source_command(&checked).unwrap(),
        codegen::emit_verified_build_c_with_source_command(&checked).unwrap(),
    )
}

#[test]
fn small_printing_builds_omit_only_runtime_and_others_keep_their_bytes() {
    for source in [PRINT, CALL] {
        let (ordinary, small) = command_c(source);
        assert!(small.len() < ordinary.len());
        for absent in [ARGUMENT_READ, "spx_host_stdin_read_v1(", "spx_bytes_set("] {
            assert!(ordinary.contains(absent), "{absent}");
            assert!(!small.contains(absent), "{absent}");
        }
        for retained in [
            "open(\".\"",
            "spx_language_command_input_is_valid_v1(&input)",
        ] {
            assert!(ordinary.contains(retained), "{retained}");
            assert!(small.contains(retained), "{retained}");
        }
        // The lowering of the program itself is the ordinary one.
        let lowered = |c: &str| {
            let start = c.find("spx_decl_").unwrap();
            let end = c.find("static int spx_source_command_usage_v1(").unwrap();
            c[start..end].to_owned()
        };
        assert_eq!(lowered(&small), lowered(&ordinary));
    }
    for (name, source) in [
        (
            "loop",
            PRINT.replace("0 }", "let mut n = 0; while n < 3 { n = n + 1; } n }"),
        ),
        (
            "contract",
            CALL.replace("-> i64 { left", "-> i64 requires left > 0 { left"),
        ),
        (
            "arguments",
            PRINT
                .replace(
                    "printing;",
                    "printing;\npermit { process.args.read, process.stdout.write }",
                )
                .replace(
                    "-> i64 {",
                    "-> i64 uses { process.args.read, process.stdout.write } {",
                )
                .replace("0 }", "i64_from_usize(args_len()) }"),
        ),
    ] {
        let (ordinary, built) = command_c(&source);
        assert!(built == ordinary, "{name}");
    }
}

#[test]
fn small_printing_builds_behave_as_the_ordinary_c() {
    use std::process::Command;
    if !crate::backend_tools::command_available("clang") {
        return;
    }
    let root = std::env::temp_dir().join(format!("spx-small-command-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let many = vec!["a"; 17];
    for (name, source, status, stdout) in [
        ("print", PRINT.to_owned(), 0, "checked\n"),
        ("call", CALL.to_owned(), 0, "1001\n"),
        // A printed helper name is text, not a use of the helper.
        (
            "name",
            PRINT.replace("checked", "spx_host_arg_utf8_v1( \\\" é"),
            0,
            "spx_host_arg_utf8_v1( \" é\n",
        ),
        (
            "repeated",
            PRINT.replace("0 }", "println(\"again\"); 7 }"),
            7,
            "checked\nagain\n",
        ),
        ("range", PRINT.replace("0 }", "300 }"), 1, "checked\n"),
        (
            "overflow",
            CALL.replace("println", "println(\"before\"); println")
                .replace("combine(1,", "combine(9223372036854775807,"),
            1,
            "before\n",
        ),
        (
            "depth",
            CALL.replace("{ left + right }", "{ combine(left, right) + 1 }"),
            1,
            "",
        ),
    ] {
        let (ordinary, small) = command_c(&source);
        assert_ne!(small, ordinary, "{name}");
        let programs = [("ordinary", ordinary), ("small", small)].map(|(kind, c)| {
            let path = root.join(format!("{name}-{kind}.c"));
            let output = root.join(format!("{name}-{kind}.exe"));
            std::fs::write(&path, c).unwrap();
            let mut clang = Command::new("clang");
            clang.args([
                "-std=c11",
                "-O2",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-Wno-tautological-compare",
            ]);
            #[cfg(all(windows, target_env = "gnu"))]
            clang.arg("-municode");
            let built = clang.arg(&path).arg("-o").arg(&output).output().unwrap();
            assert!(
                built.status.success(),
                "{name} {kind}: {}",
                String::from_utf8_lossy(&built.stderr)
            );
            output
        });
        let run = |arguments: &[std::ffi::OsString]| {
            let [ordinary, small] = programs.each_ref().map(|program| {
                let output = Command::new(program).args(arguments).output().unwrap();
                (output.status.code(), output.stdout, output.stderr)
            });
            assert_eq!(small, ordinary, "{name}");
            small
        };
        let (code, written, _) = run(&[]);
        assert_eq!(code, Some(status), "{name}");
        assert_eq!(
            String::from_utf8_lossy(&written).replace("\r\n", "\n"),
            stdout,
            "{name}"
        );
        run(&["é".into(), "".into()]);
        // Arguments that the program never reads are still refused.
        let many: Vec<_> = many.iter().map(Into::into).collect();
        assert_eq!(run(&many).0, Some(2), "{name}");
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt as _;
            let invalid = std::ffi::OsString::from_vec(vec![0xff]);
            assert_eq!(run(&[invalid]).0, Some(2), "{name}");
        }
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn verified_native_matches_ordinary_emission_and_refuses_bad_sources() {
    for (name, source) in [("pure", PURE), ("owning", OWN), ("protocol", PROTOCOL)] {
        let ast = parse(source, "verified.spx").unwrap();
        let expected = codegen::emit_c(&ast).unwrap_or_else(|error| panic!("{name}: {error}"));
        let checked = VerifiedSource::check(ast).unwrap();
        assert_eq!(
            codegen::emit_verified_c(&checked).unwrap(),
            expected,
            "{name}"
        );
    }
    let ast = parse(PRINT, "verified.spx").unwrap();
    let expected = codegen::emit_c_with_source_command(&ast).unwrap();
    let checked = VerifiedSource::check(ast).unwrap();
    assert_eq!(
        codegen::emit_verified_c_with_source_command(&checked).unwrap(),
        expected
    );

    let invalid = parse(&PURE.replace("40 + 2", "missing + true"), "bad.spx").unwrap();
    let expected: Vec<_> = semaprax::verify::verify(&invalid)
        .iter()
        .map(|d| d.json())
        .collect();
    assert!(!expected.is_empty());
    let actual: Vec<_> = VerifiedSource::check(invalid)
        .unwrap_err()
        .iter()
        .map(|d| d.json())
        .collect();
    assert_eq!(actual, expected);
}
