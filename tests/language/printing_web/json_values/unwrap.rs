use super::{fails, format, formatted, graph, parse, prints, Path};

fn duplicate_key(padding: usize) -> (String, String, String) {
    let key = format!(
        "é{} at byte 777 (line 1, column 2) at byte 888 (line",
        "x".repeat(padding)
    );
    let prefix = format!(r#"{{"{key}":1, "#);
    let duplicate = format!(r#"{prefix}"\u00e9{}":2}}"#, &key['é'.len_utf8()..]);
    let reason = format!("the key \"{key}\" stands twice in one object");
    (duplicate, reason, prefix)
}

#[test]
fn unwrap_passes_the_final_diagnostic_byte_to_the_contract() {
    let path = Path::new("json.spx");
    let (duplicate, reason, prefix) = duplicate_key(0);
    let (long, long_reason, long_prefix) = duplicate_key(1024);
    let mut returned = String::from(
        "module app.json;\n\nfn show(text: string) {\n    match json_parse(text) { \
         Ok(v) => println(v), Err(e) => println(e), }\n}\n\nfn main() {\n",
    );
    let mut expected = String::new();
    for (text, reason, before) in [
        (duplicate.as_str(), reason.as_str(), prefix.as_str()),
        (long.as_str(), long_reason.as_str(), long_prefix.as_str()),
        (
            r#""é"#,
            "expected `\"`, as the text that starts at byte 0 is open",
            r#""é"#,
        ),
        ("[1,]", "expected a value", "[1,"),
    ] {
        let byte = before.len();
        let column = before.chars().count() + 1;
        let source = format!(
            "module app.json;\n\nfn main() {{\n    let v = json_parse({text:?}).unwrap();\n    println(v);\n}}\n"
        );
        let short = formatted(&source, path).unwrap();
        assert!(!short.contains("fn json_must("));
        assert_eq!(formatted(&short, path).unwrap(), short);
        let mut program = parse(&source, path).unwrap();
        semaprax::write_main_identity(&mut program);
        let again = parse(&short, path).unwrap();
        assert_eq!(
            graph::to_json(&again).unwrap(),
            graph::to_json(&program).unwrap()
        );
        let full = format::canonical(&again);
        assert_eq!(format::canonical(&parse(&full, path).unwrap()), full);
        fails(
            &short,
            ["`requires` precondition was false", "requires"],
            "semaprax.contract.v1 1",
        );

        // The failure status alone does not expose the argument. In a separate
        // expanded copy, accept only the exact (byte, false) pair. json_must
        // then returns its otherwise unreachable null sentinel.
        let guard = "requires is_valid_json";
        assert_eq!(full.matches(guard).count(), 1);
        let probe = full.replace(guard, &format!("requires !is_valid_json && byte == {byte}"));
        prints(&probe, 0, "null\n");

        returned.push_str(&format!("    show({text:?});\n"));
        expected.push_str(&format!(
            "{reason} at byte {byte} (line 1, column {column})\n"
        ));
    }
    returned.push_str(
        r#"    let v = json_parse("\"é at byte 777 (line\"").unwrap();
    println(v);
}
"#,
    );
    expected.push_str("\"é at byte 777 (line\"\n");
    prints(&returned, 0, &expected);
}

#[test]
fn unwrap_builds_one_view_of_the_long_diagnostic() {
    use super::super::{command_available, Fixture};
    use crate::native_names::declaration as symbol;

    if !command_available("clang") {
        return;
    }
    let (text, reason, prefix) = duplicate_key(1024);
    let suffix = format!(
        " at byte {} (line 1, column {})",
        prefix.len(),
        prefix.chars().count() + 1
    );
    // Keep the previous reverse search as a separate entry in the same image.
    // Count only views of the complete error, excluding the input and keys.
    let source = format!(
        r#"module app.json;

@id("app.before")
fn before() -> i64 {{
    match json_parse({text:?}) {{
        Ok(v) => -1,
        Err(error) => {{
            let mut marker = string_len(error) - 9;
            while marker > 0 && !json_has_word(string_as_str(error), marker, str" at byte ") {{
                marker = marker - 1;
            }}
            marker
        }},
    }}
}}

@id("app.main")
fn main() -> i64 {{
    let v = json_parse({text:?}).unwrap();
    0
}}
"#
    );
    let program = semaprax::check(&source, "views.spx").unwrap();
    let emitted = semaprax::codegen::emit_c(&program).unwrap();
    let signature = "spx_str_v1 spx_string_as_str(const char *value) {";
    assert_eq!(emitted.matches(signature).count(), 1);
    let counted = emitted.replacen(signature, &format!(
        "{signature}\n    if (spx_string_length_v10(value) == {} && memcmp(value, \"the key \", 8) == 0) ++diagnostic_views;",
        reason.len() + suffix.len()
    ), 1);
    let mut probe = format!(
        "static unsigned diagnostic_views;\n{counted}\n#define BEFORE {}\n#define CURRENT {}\n",
        symbol("app.before"),
        symbol("app.main")
    );
    probe.push_str(
        r#"
#include <stdio.h>
int main(void) {
    struct spx_status_entry entries[8];
    struct spx_context context = {0};
    if (!spx_context_init(&context,19,entries,8,NULL,NULL,NULL)) return 1;
    int64_t result = -1;
    if (BEFORE(&context,&result) != 0) return 2;
    printf("%lld:%u\n", (long long)result, diagnostic_views);
    diagnostic_views = 0;
    result = -1;
    spx_status_token token = CURRENT(&context,&result);
    if (!token || result != -1) return 3;
    const struct spx_normalized_status *status = spx_status_resolve(&context,token);
    if (!status || status->code != 1 || strcmp(status->domain_id,"semaprax.contract.v1")) return 4;
    printf("%u\n", diagnostic_views);
    return 0;
}
"#,
    );
    let mut fixture = Fixture::new(&source);
    let observed = fixture.native(&probe, "-O0");
    fixture.cleanup();
    let prior = format!("{}:{}", reason.len(), suffix.len() - " at byte ".len() + 1);
    assert_eq!(observed.lines().collect::<Vec<_>>(), [prior.as_str(), "1"]);
}
