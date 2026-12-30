use super::super::{parse, BODY};

fn function(body: &str) -> String {
    format!("semaprax! {{ mod dispatch; fn select(tag: i64) -> i64 {{ {body} }} }}")
}

#[test]
fn scalar_dispatch_lowers_and_replays_matcher() {
    let source = function("match tag { -1 => { let n = 1; n }, 0 => 10, _ => 20, }");
    let declaration = parse(&source).unwrap();
    assert!(
        declaration
            .source
            .contains("if tag == -1 { let n = 1; n } else if tag == 0 { 10 } else { 20 }"),
        "{}",
        declaration.source
    );
    let rebound = parse(&format!("semaprax! {{ {} }}", declaration.pattern)).unwrap();
    assert_eq!(rebound.pattern, declaration.pattern);
    assert_eq!(rebound.source, declaration.source);

    let branch = function("if tag > 0 { match tag { 1 => 2, _ => 3 } } else { 4 }");
    let lowered = parse(&branch).unwrap();
    assert!(lowered.source.contains("if tag == 1 { 2 } else { 3 }"));
    let boolean = "semaprax! { mod dispatch; fn select(tag: bool) -> i64 { match tag { true => 1, false => 2, _ => 3, } } }";
    let lowered = parse(boolean).unwrap();
    assert!(lowered
        .source
        .contains("if tag == true { 1 } else if tag == false { 2 } else { 3 }"));
}

#[test]
fn scalar_dispatch_admits_at_most_32_distinct_cases() {
    let arms = (0..32).map(|n| format!("{n} => {n}, ")).collect::<String>();
    assert!(parse(&function(&format!("match tag {{ {arms}_ => 0 }}"))).is_ok());
    assert_eq!(
        parse(&function(&format!(
            "match tag {{ {arms}32 => 32, _ => 0 }}"
        )))
        .err()
        .as_deref(),
        Some(BODY)
    );
    let extrema = "match tag { -9223372036854775808 => 1, 9223372036854775807 => 2, _ => 0 }";
    assert!(parse(&function(extrema)).is_ok());
}

#[test]
fn scalar_dispatch_refuses_ambiguous_or_non_tail_forms() {
    for body in [
        "match tag { _ => 0 }",
        "match tag { 0 => 0 }",
        "match tag { _ => 0, 1 => 1 }",
        "match tag { 0 => 0, _ => 1, 1 => 2 }",
        "match tag { 0 => 0, 0 => 1, _ => 2 }",
        "match tag { -1 => 0, -1 => 1, _ => 2 }",
        "match tag { true => 0, 1 => 1, _ => 2 }",
        "match tag { 1_0 => 0, _ => 1 }",
        "match tag { 1i64 => 0, _ => 1 }",
        "match tag { 01 => 0, _ => 1 }",
        "match tag { -0 => 0, _ => 1 }",
        "match tag { 9223372036854775808 => 0, _ => 1 }",
        "match tag { -9223372036854775809 => 0, _ => 1 }",
        "match tag { 0 => 0 1 => 1, _ => 2 }",
        "match tag { 0 | 1 => 0, _ => 1 }",
        "match tag { 0..=1 => 0, _ => 1 }",
        "match tag { n if n > 0 => n, _ => 0 }",
        "match (tag) { 0 => 0, _ => 1 }",
        "match tag + 1 { 0 => 0, _ => 1 }",
        "let n = match tag { 0 => 0, _ => 1 }; n",
        "1 + match tag { 0 => 0, _ => 1 }",
    ] {
        assert_eq!(
            parse(&function(body)).err().as_deref(),
            Some(BODY),
            "{body}"
        );
    }
}
