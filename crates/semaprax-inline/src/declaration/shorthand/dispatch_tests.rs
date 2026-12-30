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
        "match tag { 0 || 1 => 0, _ => 1 }",
        "match tag { 0..= => 0, _ => 1 }",
        "match tag { n if n > 0 => n, _ => 0 }",
        "match { 0 => 0, _ => 1 }",
        "match tag, tag { 0 => 0, _ => 1 }",
        "match tag += 1 { 0 => 0, _ => 1 }",
        "match &tag { 0 => 0, _ => 1 }",
        "match pick!(tag) { 0 => 0, _ => 1 }",
        "match $tag { 0 => 0, _ => 1 }",
        "1 + match tag { 0 => 0, _ => 1 }",
    ] {
        assert_eq!(
            parse(&function(body)).err().as_deref(),
            Some(BODY),
            "{body}"
        );
    }
}

#[test]
fn scalar_dispatch_alternatives_and_guarded_fallthrough_replay() {
    let source = function("match tag { 0 | 1 => 0, _ => 1 }");
    let declaration = parse(&source).unwrap();
    let compact: String = declaration
        .source
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    assert!(
        compact.contains("tag==0") && compact.contains("tag==1") && compact.contains("||"),
        "{compact}"
    );
    let rebound = parse(&format!("semaprax! {{ {} }}", declaration.pattern)).unwrap();
    assert_eq!(rebound.pattern, declaration.pattern);
    assert_eq!(rebound.source, declaration.source);

    let guarded = function(
        "match tag { 1 | -2 if tag > 0 => 10, 1 | -2 => 20, _ if tag < 0 => 30, _ => 40 }",
    );
    let declaration = parse(&guarded).unwrap();
    let compact: String = declaration
        .source
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    assert_eq!(compact.matches("tag==1").count(), 2, "{compact}");
    assert_eq!(compact.matches("tag==-2").count(), 2, "{compact}");
    for token in ["||", "&&", "tag>0", "tag<0", "else"] {
        assert!(compact.contains(token), "{token}: {compact}");
    }
    let rebound = parse(&format!("semaprax! {{ {} }}", declaration.pattern)).unwrap();
    assert_eq!(rebound.pattern, declaration.pattern);
    assert_eq!(rebound.source, declaration.source);

    let boolean = "semaprax! { mod dispatch; fn select(tag: bool) -> i64 { match tag { true | false if tag => 1, true | false => 2, _ => 3 } } }";
    let declaration = parse(boolean).unwrap();
    let compact: String = declaration
        .source
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    assert!(
        compact.contains("tag==true")
            && compact.contains("tag==false")
            && compact.contains("||")
            && compact.contains("&&")
    );
    let rebound = parse(&format!("semaprax! {{ {} }}", declaration.pattern)).unwrap();
    assert_eq!(rebound.source, declaration.source);
    assert_eq!(rebound.pattern, declaration.pattern);
}

#[test]
fn scalar_dispatch_guarded_budget_and_hostile_guards() {
    let arms = (0..31).map(|n| format!("{n} => {n}, ")).collect::<String>();
    assert!(parse(&function(&format!(
        "match tag {{ {arms}_ if tag < 0 => 0, _ => 1 }}"
    )))
    .is_ok());
    assert_eq!(
        parse(&function(&format!(
            "match tag {{ {arms}_ if tag < 0 => 0, _ if tag > 0 => 1, _ => 2 }}"
        )))
        .err()
        .as_deref(),
        Some(BODY)
    );
    for body in [
        "match tag { _ if tag > 0 => 1, _ => 0 }",
        "match tag { 0 if => 1, _ => 0 }",
        "match tag { 0 if () => 1, _ => 0 }",
        "match tag { 0 if check!(tag) => 1, _ => 0 }",
        "match tag { 0 if tag = 1 => 1, _ => 0 }",
        "match tag { 0 if $guard => 1, _ => 0 }",
        "match tag { 0 | => 1, _ => 0 }",
        "match tag { | 0 => 1, _ => 0 }",
        "match tag { 0 | 0 => 1, _ => 0 }",
        "match tag { 0 | 0 if tag > 0 => 1, _ => 0 }",
        "match tag { 0 => 1, 0 | 1 if tag > 0 => 2, _ => 0 }",
        "match tag { 0 => 1, 1 | 0 => 2, _ => 0 }",
        "match tag { 0 if tag > 0 => 1, _ if tag < 0 => 2 }",
        "match tag { 0 => 1, _ => 2, _ if tag > 0 => 3 }",
        "match tag { name if tag > 0 => 1, _ => 0 }",
    ] {
        assert_eq!(
            parse(&function(body)).err().as_deref(),
            Some(BODY),
            "{body}"
        );
    }
}

#[test]
fn scalar_dispatch_computes_once_and_avoids_capture() {
    for expr in ["(tag)", "tag + 1", "pick(tag, 1)", "tag & 3"] {
        let host = function(&format!("match {expr} {{ 0 | 1 => 2, _ => 3 }}"));
        let declaration = parse(&host).unwrap();
        let compact: String = declaration.source.split_whitespace().collect();
        let value: String = expr.split_whitespace().collect();
        assert!(compact.contains(&format!(
            "letspx_match_0={value};ifspx_match_0==0||spx_match_0==1"
        )));
        assert_eq!(compact.matches(&value).count(), 1);
        let replay = parse(&format!("semaprax! {{ {} }}", declaration.pattern)).unwrap();
        assert_eq!(replay.source, declaration.source);
        assert_eq!(replay.pattern, declaration.pattern);
    }
    let host = "semaprax! { mod dispatch; fn apply(spx_match_0: i64, tag: i64) -> i64 {
        let spx_match_1 = tag;
        match tag + 1 {
            1 => { match tag < 0 { true => spx_match_3, _ => spx_match_1 } },
            _ => tag,
        }
    } }";
    let source = parse(host).unwrap().source;
    assert!(source.contains("let spx_match_2 = tag + 1;"), "{source}");
    assert!(source.contains("let spx_match_4 = tag < 0;"), "{source}");
    assert!(!source.contains("let spx_match_3"));
}

#[test]
fn scalar_dispatch_signed_ranges_replay_without_expansion() {
    let input = function(
        "match tag {
        -9223372036854775808..-2 | 9..=9223372036854775807 if enabled(tag) => 3,
        -3..=-2 => 2, -1 | 0..2 => 1, 2..=2 => 0, _ => 4
    }",
    );
    let decl = parse(&input).unwrap();
    assert!(decl.source.contains("if (tag >= -9223372036854775808 && tag < -2 || tag >= 9 && tag <= 9223372036854775807) && (enabled (tag))"), "{}", decl.source);
    assert_eq!(decl.source.matches("enabled").count(), 1);
    assert!(decl.source.contains("tag == -1 || tag >= 0 && tag < 2"));
    let replay = parse(&format!("semaprax! {{ {} }}", decl.pattern)).unwrap();
    assert_eq!(replay.source, decl.source);
    assert_eq!(replay.pattern, decl.pattern);
    let adjacent = (0..32)
        .map(|a| format!("{a}..{} => 1, ", a + 1))
        .collect::<String>();
    assert!(parse(&function(&format!("match tag {{ {adjacent}_ => 0 }}"))).is_ok());
    assert_eq!(
        parse(&function(&format!(
            "match tag {{ {adjacent}32..33 => 1, _ => 0 }}"
        )))
        .err()
        .as_deref(),
        Some(BODY)
    );
}

#[test]
fn scalar_dispatch_refuses_empty_noncanonical_or_overlapping_ranges() {
    for case in [
        "1..1",
        "3..=2",
        "-9223372036854775808..-9223372036854775808",
        "0..=9223372036854775808",
        "-9223372036854775809..0",
        "true..=false",
        "1..=true",
        "1..=2 | true",
        "0..=01",
        "-0..3",
        "1..=2i64",
        "1..=1_0",
        "1...2",
        "1..2..3",
        "1..=3 | 3",
        "2 | 1..4",
        "-5..0 | -2..2",
        "1..=3 => 2, 3..4",
        "1..=3 => 2, 2 if tag > 0",
        "0 => 2, -1..1",
        "0..2 => 2, 0..2",
    ] {
        let input = function(&format!("match tag {{ {case} => 1, _ => 0 }}"));
        assert_eq!(parse(&input).err().as_deref(), Some(BODY), "{case}");
    }
}

#[test]
fn scalar_dispatch_let_match_lowers_exactly_and_replays() {
    let host = function("let n = match tag { 0 => 0, _ => 1 }; n");
    let declaration = parse(&host).unwrap();
    assert!(
        declaration
            .source
            .contains("let n = if tag == 0 { 0 } else { 1 }; n"),
        "{}",
        declaration.source
    );
    let replay = parse(&format!("semaprax! {{ {} }}", declaration.pattern)).unwrap();
    assert_eq!(replay.source, declaration.source);
    assert_eq!(replay.pattern, declaration.pattern);
}

#[test]
fn scalar_dispatch_let_computed_guards_nested_branches_and_hygiene() {
    let host = function("let spx_match_0 = tag; let n = match tag + 1 { 1 | -2 if tag > 0 => { let x = 10; x }, _ => 20 }; let m = match tag + 2 { 0 => n, _ => spx_match_0 }; if tag > 0 { let v = match tag { 1 => n, _ => m }; v } else { n + m }");
    let declaration = parse(&host).unwrap();
    let text = &declaration.source;
    let first = text.find("let spx_match_1 = tag + 1;").unwrap();
    let n = text.find("let n = if").unwrap();
    let second = text.find("let spx_match_2 = tag + 2;").unwrap();
    let m = text.find("let m = if").unwrap();
    assert!(first < n && n < second && second < m, "{text}");
    assert_eq!(text.matches("tag + 1").count(), 1);
    assert_eq!(text.matches("tag + 2").count(), 1);
    assert!(
        text.contains("let v = if tag == 1 { n } else { m }; v"),
        "{text}"
    );
    assert!(
        text.contains("tag > 0") && text.contains("let x = 10; x"),
        "{text}"
    );
    let replay = parse(&format!("semaprax! {{ {} }}", declaration.pattern)).unwrap();
    assert_eq!(replay.source, declaration.source);
    assert_eq!(replay.pattern, declaration.pattern);
}

#[test]
fn scalar_dispatch_let_match_rejects_bad_initializers() {
    for body in [
        "let n = match tag { 0 => 0 }; n",
        "let n = match tag { _ => 0 }; n",
        "let n = match tag { 0 => 0, 0 => 1, _ => 2 }; n",
        "let n = match tag { 0 if tag = 1 => 0, _ => 1 }; n",
        "let n = match pick!(tag) { 0 => 0, _ => 1 }; n",
        "let n = match tag { x => x, _ => 1 }; n",
        "let n = 1 + match tag { 0 => 0, _ => 1 }; n",
        "let mut n = match tag { 0 => 0, _ => 1 }; n",
    ] {
        assert_eq!(
            parse(&function(body)).err().as_deref(),
            Some(BODY),
            "{body}"
        );
    }
}

#[test]
fn scalar_dispatch_open_ranges_lower_and_replay() {
    for (pattern, comparison) in [
        ("..2", "tag < 2"),
        ("..=2", "tag <= 2"),
        ("2..", "tag >= 2"),
        ("..=-9223372036854775808", "tag <= -9223372036854775808"),
        ("9223372036854775807..", "tag >= 9223372036854775807"),
        ("..=9223372036854775807", "tag <= 9223372036854775807"),
        ("-9223372036854775808..", "tag >= -9223372036854775808"),
    ] {
        let declaration = parse(&function(&format!(
            "match tag {{ {pattern} => 1, _ => 0 }}"
        )))
        .unwrap();
        assert!(
            declaration
                .source
                .contains(&format!("if {comparison} {{ 1 }} else {{ 0 }}")),
            "{}",
            declaration.source
        );
        let replay = parse(&format!("semaprax! {{ {} }}", declaration.pattern)).unwrap();
        assert_eq!(replay.source, declaration.source);
        assert_eq!(replay.pattern, declaration.pattern);
    }
    let source =
        function("match tag { ..-2 | 3.. if tag != 0 => 10, ..=-2 => 20, 3.. => 30, _ => 40 }");
    let declaration = parse(&source).unwrap();
    assert!(
        declaration
            .source
            .contains("if (tag < -2 || tag >= 3) && (tag != 0)"),
        "{}",
        declaration.source
    );
    assert!(declaration.source.contains("else if tag <= -2"));
    assert!(declaration.source.contains("else if tag >= 3"));
    let replay = parse(&format!("semaprax! {{ {} }}", declaration.pattern)).unwrap();
    assert_eq!(replay.source, declaration.source);
    assert_eq!(replay.pattern, declaration.pattern);
}

#[test]
fn scalar_dispatch_open_range_budget_and_refusals() {
    let adjacent = (0..31)
        .map(|n| format!("{n}..{} => 1, ", n + 1))
        .collect::<String>();
    assert!(parse(&function(&format!(
        "match tag {{ ..0 => 1, {adjacent}_ => 0 }}"
    )))
    .is_ok());
    assert_eq!(
        parse(&function(&format!(
            "match tag {{ ..0 => 1, {adjacent}31.. => 1, _ => 0 }}"
        )))
        .err()
        .as_deref(),
        Some(BODY)
    );
    for pattern in [
        "..",
        "..=",
        "..-9223372036854775808",
        "..9223372036854775808",
        "..=-9223372036854775809",
        "9223372036854775808..",
        "-0..",
        "..01",
        "..=1i64",
        "1_0..",
        "..true",
        "false..",
        "..2 | 1",
        "2.. | 3",
        "..2 | 1..",
        "..=2 => 1, 2..",
        "2.. => 1, ..=2",
        "..2 => 1, 1 if tag > 0",
    ] {
        let input = function(&format!("match tag {{ {pattern} => 1, _ => 0 }}"));
        assert_eq!(parse(&input).err().as_deref(), Some(BODY), "{pattern}");
    }
}

#[test]
fn scalar_dispatch_contract_match_lowers_and_replays() {
    let host = "semaprax! { mod math; fn f(x: i64, enabled: bool) -> i64 requires (match x { ..0 => enabled, _ => true }) ensures (match x { ..0 => result == -1, 0..=9 if enabled => result == 42, _ => result == 0 }) { 0 } }";
    let declaration = parse(host).unwrap();
    assert!(
        declaration
            .source
            .contains("requires (if x < 0 { enabled } else { true })"),
        "{}",
        declaration.source
    );
    assert!(declaration.source.contains("ensures (if x < 0 { result == - 1 } else if (x >= 0 && x <= 9) && (enabled) { result == 42 } else { result == 0 })"), "{}", declaration.source);
    let replay = parse(&format!("semaprax! {{ {} }}", declaration.pattern)).unwrap();
    assert_eq!(replay.source, declaration.source);
    assert_eq!(replay.pattern, declaration.pattern);
}

#[test]
fn scalar_dispatch_contract_match_rejects_non_whole_and_invalid_forms() {
    for expr in [
        "match x + 1 { 0 => true, _ => false }",
        "match (x) { 0 => true, _ => false }",
        "match pick(x) { 0 => true, _ => false }",
        "match x { 0 => { true }, _ => false }",
        "match x { 0 => true }",
        "match x { _ => true }",
        "match x { 0 => check!(x), _ => false }",
        "match x { 0 if guard!(x) => true, _ => false }",
        "match x { 0 || 1 => true, _ => false }",
        "match x { 0 => true, 0 => false, _ => true }",
        "true && match x { 0 => true, _ => false }",
    ] {
        let host = format!("semaprax! {{ mod m; fn f(x: i64) -> i64 requires ({expr}) {{ 0 }} }}");
        assert_eq!(parse(&host).err().as_deref(), Some(BODY), "{expr}");
    }
}

#[test]
fn scalar_membership_lowers_guarded_patterns_and_replays() {
    let host = "semaprax! { mod math; fn f(tag: i64, enabled: bool) -> i64 requires (matches!(tag, 1..=4 | 7 if enabled)) ensures (matches!(result, ..=0 | 10..)) { let found = matches!(tag, 1..=4 | 7); if found && matches!(enabled, true | false if enabled) { 10 } else { 0 } } }";
    let declaration = parse(host).unwrap();
    let compact: String = declaration.source.split_whitespace().collect();
    assert!(
        compact.contains("requires(((tag>=1&&tag<=4||tag==7)&&(enabled)))"),
        "{compact}"
    );
    assert!(
        compact.contains("ensures((result<=0||result>=10))"),
        "{compact}"
    );
    assert!(
        compact.contains("letfound=(tag>=1&&tag<=4||tag==7);"),
        "{compact}"
    );
    assert!(
        compact.contains("((enabled==true||enabled==false)&&(enabled))"),
        "{compact}"
    );
    assert!(declaration.pattern.contains("matches"));
    let replay = parse(&format!("semaprax! {{ {} }}", declaration.pattern)).unwrap();
    assert_eq!(replay.pattern, declaration.pattern);
    assert_eq!(replay.source, declaration.source);
}

#[test]
fn scalar_membership_refuses_nonliteral_or_unsafe_syntax() {
    for expression in [
        "matches!(tag + 1, 0)",
        "matches!((tag), 0)",
        "matches!(pick(tag), 0)",
        "matches!(tag, _)",
        "matches!(tag, 0 | true)",
        "matches!(tag, 0 | 0)",
        "matches!(tag, 1..=4 | 4..)",
        "matches!(tag, 0 if)",
        "matches!(tag, 0 if check!(tag))",
        "matches!(tag, 0 if tag = 1)",
        "matches!(tag, 0 || 1)",
        "matches!(tag, name)",
        "other!(tag, 0)",
    ] {
        let host = format!("semaprax! {{ mod m; fn f(tag: i64) -> bool {{ {expression} }} }}");
        assert_eq!(parse(&host).err().as_deref(), Some(BODY), "{expression}");
    }
    let patterns = (0..32)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(" | ");
    let valid =
        format!("semaprax! {{ mod m; fn f(tag: i64) -> bool {{ matches!(tag, {patterns}) }} }}");
    assert!(parse(&valid).is_ok());
    let overflow = valid.replace(&format!("{patterns})"), &format!("{patterns} | 32)"));
    assert_eq!(parse(&overflow).err().as_deref(), Some(BODY));
}

#[test]
fn operand_match_arithmetic_and_call_lower_and_replay() {
    for (body, expected) in [
        (
            "4 + (match tag { 1 => 2, _ => 3 }) * 5",
            "4+(iftag==1{2}else{3})*5",
        ),
        (
            "choose(match tag { 1 => 2, _ => 3 })",
            "choose(iftag==1{2}else{3})",
        ),
        (
            "choose((match tag { 1 => 2, _ => 3 }))",
            "choose((iftag==1{2}else{3}))",
        ),
    ] {
        let declaration = parse(&function(body)).unwrap();
        let compact: String = declaration.source.split_whitespace().collect();
        assert!(compact.contains(expected), "{compact}");
        let replay = parse(&format!("semaprax! {{ {} }}", declaration.pattern)).unwrap();
        assert_eq!(replay.pattern, declaration.pattern);
        assert_eq!(replay.source, declaration.source);
    }
}

#[test]
fn operand_match_guard_and_lazy_expression_replay() {
    let body = "if tag > 0 && (match tag { 1 if tag > 0 => true, _ => false }) { 1 } else { 0 }";
    let declaration = parse(&function(body)).unwrap();
    let compact: String = declaration.source.split_whitespace().collect();
    assert!(compact.contains("&&(if"), "{compact}");
    assert!(compact.contains("tag==1"), "{compact}");
    assert!(compact.contains("tag>0"), "{compact}");
    let replay = parse(&format!("semaprax! {{ {} }}", declaration.pattern)).unwrap();
    assert_eq!(replay.pattern, declaration.pattern);
    assert_eq!(replay.source, declaration.source);
}

#[test]
fn operand_match_rejects_bad_or_unparenthesized_forms() {
    for body in [
        "1 + (match tag + 1 { 1 => 2, _ => 3 })",
        "1 + (match tag { 1 => { let n = 2; n }, _ => 3 })",
        "1 + (match tag { 1 => 2 })",
        "1 + (match tag { 1 =>, _ => 3 })",
        "1 + match tag { 1 => 2, _ => 3 }",
        "choose(1, match tag { 1 => 2, _ => 3 })",
    ] {
        assert_eq!(
            parse(&function(body)).err().as_deref(),
            Some(BODY),
            "{body}"
        );
    }
}

#[test]
fn operand_match_preserves_limits_and_nested_lazy_branches() {
    let host = function("1 + (match tag { ..0 => (match tag { -1 => 2, _ => 3 }), _ if matches!(tag, 1..=4) => tag.min(4), _ => 0 })");
    let declaration = parse(&host).unwrap();
    let compact: String = declaration.source.split_whitespace().collect();
    assert!(
        compact.contains("iftag<0{(iftag==-1{2}else{3})}"),
        "{compact}"
    );
    assert!(
        compact.contains("elseif((tag>=1&&tag<=4)){i64_min(tag,4)}"),
        "{compact}"
    );
    let cases = (0..32).map(|n| format!("{n} => {n}, ")).collect::<String>();
    let operand = |extra: &str| function(&format!("1 + (match tag {{ {cases}{extra}_ => 0 }})"));
    assert!(parse(&operand("")).is_ok());
    assert_eq!(parse(&operand("32 => 32, ")).err().as_deref(), Some(BODY));
}

#[test]
fn tuple_membership_guarded_composition_and_replay() {
    let host = "semaprax! { mod math; fn f(code: i64, attempt: i64, enabled: bool) -> bool requires (matches!((code, attempt), (408 | 429 | 500..=599, 0..3) | (409, 0) if enabled && 1 / code >= 0)) ensures (result == (enabled && matches!((code, attempt), (408, _) | (409, 0)))) { enabled && matches!((code, attempt), (408 | 429 | 500..=599, 0..3) | (409, 0) if enabled && 1 / code >= 0) } }";
    let declaration = parse(host).unwrap();
    let compact: String = declaration.source.split_whitespace().collect();
    for term in [
        "code==408",
        "code==429",
        "code>=500",
        "code<=599",
        "attempt>=0",
        "attempt<3",
        "code==409",
        "attempt==0",
        "1/code>=0",
    ] {
        assert!(compact.contains(term), "{term}: {compact}");
    }
    assert!(declaration.pattern.contains("matches"));
    let replay = parse(&format!("semaprax! {{ {} }}", declaration.pattern)).unwrap();
    assert_eq!(replay.pattern, declaration.pattern);
    assert_eq!(replay.source, declaration.source);
}

#[test]
fn tuple_membership_bool_open_ranges_and_selector_limit() {
    for (params, expr) in [
        (
            "code: i64, active: bool",
            "matches!((code, active), (..0, true) | (0.., false))",
        ),
        (
            "a:i64,b:i64,c:i64,d:i64,e:i64,f:i64,g:i64,h:i64",
            "matches!((a, b, c, d, e, f, g, h), (0, 1, 2, 3, 4, 5, 6, 7))",
        ),
        (
            "a:i64,b:i64",
            "matches!((a, b,), (1..=4, 2..6,) | (3..=4, 6..),)",
        ),
    ] {
        let host = format!("semaprax! {{ mod m; fn test({params}) -> bool {{ {expr} }} }}");
        let declaration = parse(&host).unwrap();
        let replay = parse(&format!("semaprax! {{ {} }}", declaration.pattern)).unwrap();
        assert_eq!(replay.source, declaration.source);
        assert_eq!(replay.pattern, declaration.pattern);
    }
    let alternatives = (0..31)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(" | ");
    let host = format!("semaprax! {{ mod m; fn f(a: i64, b: i64) -> bool {{ matches!((a, b), ({alternatives}, 0)) }} }}");
    assert!(parse(&host).is_ok());
    let overflow = host.replace(
        &format!("{alternatives}, 0"),
        &format!("{alternatives} | 31, 0"),
    );
    assert_eq!(parse(&overflow).err().as_deref(), Some(BODY));
}

#[test]
fn tuple_membership_rejects_bad_shapes_and_overlaps() {
    for expr in [
        "matches!((a,), (0,))",
        "matches!((a, b), (0, 1, 2))",
        "matches!((a, b), (0,))",
        "matches!((a, a), (0, 1))",
        "matches!((a + 1, b), (0, 1))",
        "matches!((a, b), (0 | true, 1))",
        "matches!((a, b), (0, true) | (1, 0))",
        "matches!((a, b), (1..=4, 2..6) | (3..=4, 5..))",
        "matches!((a, b), (1 | 3, 2) | (3 | 4, 2))",
        "matches!((a, b), ((0, 1), 2))",
        "matches!((a, b), (0, _) | (0, 1))",
        "matches!((a, b), (_, 0))",
        "matches!((a, b), (0, 1) | (0, 1))",
        "matches!((a, b), (0, 1) if check!(a))",
        "matches!((a, b), (0, 1) if a = 1)",
        "matches!((a, b), (0 || 1, 2))",
        "matches!((a, b), (name, 1))",
    ] {
        let host = format!("semaprax! {{ mod m; fn f(a: i64, b: i64) -> bool {{ {expr} }} }}");
        assert_eq!(parse(&host).err().as_deref(), Some(BODY), "{expr}");
    }
    let many = "matches!((a,b,c,d,e,f,g,h,i), (0,0,0,0,0,0,0,0,0))";
    let host = format!("semaprax! {{ mod m; fn f(a:i64,b:i64) -> bool {{ {many} }} }}");
    assert_eq!(parse(&host).err().as_deref(), Some(BODY));
}
