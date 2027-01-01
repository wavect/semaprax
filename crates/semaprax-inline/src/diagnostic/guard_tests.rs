use super::*;

const HOST: &str = "fn f(tag:i64, enabled:bool) -> i64 { match tag { 1 | -2 if enabled && tag > 0 => 10, _ if tag < 0 => 20, _ => 30, } }";
const SOURCE: &str = "fn f(tag:i64, enabled:bool) -> i64 { if (tag == 1 || tag == -2) && (enabled && tag > 0) { 10 } else if (tag < 0) { 20 } else { 30 } }";

fn locate(source: &str, offset: usize) -> Option<(usize, usize)> {
    let host: TokenStream = HOST.parse().unwrap();
    expression_location(source, &host, offset)
}

fn host_at(text: &str) -> (usize, usize) {
    (1, HOST.find(text).unwrap() + 1)
}

#[test]
fn match_arm_locations_guarded_alternatives_and_injected_tokens() {
    for (generated, authored) in [
        ("tag ==", "tag {"),
        ("-2", "-2"),
        ("enabled &&", "enabled &&"),
        ("tag > 0", "tag > 0"),
        ("tag < 0", "tag < 0"),
        ("10", "10"),
        ("20", "20"),
        ("30", "30"),
    ] {
        assert_eq!(
            locate(SOURCE, SOURCE.find(generated).unwrap()),
            Some(host_at(authored)),
            "{generated}"
        );
    }
    for generated in ["==", "||", ") &&", "else if"] {
        let start = SOURCE.find(generated).unwrap() + usize::from(generated == ") &&") * 2;
        assert_eq!(locate(SOURCE, start), None, "{generated}");
    }
    let repeated_selector = SOURCE.find("|| tag").unwrap() + 3;
    assert_eq!(locate(SOURCE, repeated_selector), None);
}

#[test]
fn match_arm_locations_guarded_mismatch_fails_closed() {
    for source in [
        SOURCE.replace("enabled && tag > 0", "enabled || tag > 0"),
        SOURCE.replace("tag == -2", "tag == -3"),
    ] {
        assert_eq!(locate(&source, source.find("30").unwrap()), None);
    }
}

#[test]
fn range_endpoints_and_guards_map_but_generated_tokens_do_not() {
    let host_text =
        "fn f(tag:i64) -> i64 { match tag { -9..=-2 | 4..8 if tag > 0 => 10, _ => 20 } }";
    let host: TokenStream = host_text.parse().unwrap();
    let source = "fn f(tag:i64) -> i64 { if (tag >= -9 && tag <= -2 || tag >= 4 && tag < 8) && (tag > 0) { 10 } else { 20 } }";
    for (generated, authored) in [
        ("tag >=", "tag {"),
        ("-9", "-9"),
        ("-2", "-2"),
        ("4 &&", "4.."),
        ("8)", "8 if"),
        ("tag > 0", "tag > 0"),
        ("10", "10"),
        ("20", "20"),
    ] {
        assert_eq!(
            expression_location(source, &host, source.find(generated).unwrap()),
            Some((1, host_text.find(authored).unwrap() + 1)),
            "{generated}"
        );
    }
    for injected in [">=", "&& tag", "<=", "||", "tag < 8", "< 8"] {
        assert_eq!(
            expression_location(source, &host, source.find(injected).unwrap()),
            None,
            "{injected}"
        );
    }
    for broken in [
        source.replace("tag <= -2", "tag < -2"),
        source.replace("tag < 8", "tag <= 8"),
        source.replace("tag >= -9", "tag >= -8"),
        source.replace("&& tag <=", "|| tag <="),
    ] {
        assert_eq!(
            expression_location(&broken, &host, broken.find("20").unwrap()),
            None
        );
    }
}

#[test]
fn match_local_tracks_both_bindings_and_the_later_expression() {
    let text = "fn f(x:i64) -> i64 { let a = match x + 1 { 0 => 10, _ => 20 }; let b = match a { 10 => 4, _ => 9 }; b + a }";
    let host: TokenStream = text.parse().unwrap();
    let source = "fn f(x:i64) -> i64 { let spx_match_0 = x + 1; let a = if spx_match_0 == 0 { 10 } else { 20 }; let b = if a == 10 { 4 } else { 9 }; b + a }";
    for (spx, rust) in [
        ("x + 1", "x + 1"),
        ("a = if", "a = match"),
        ("20", "20"),
        ("a == 10", "a { 10"),
        ("4 }", "4,"),
        ("b + a", "b + a"),
    ] {
        assert_eq!(
            expression_location(source, &host, source.find(spx).unwrap()),
            Some((1, text.find(rust).unwrap() + 1)),
            "{spx}"
        );
    }
    for injected in [
        "let spx",
        "spx_match_0 =",
        "spx_match_0 ==",
        "if a",
        "== 10",
    ] {
        assert_eq!(
            expression_location(source, &host, source.find(injected).unwrap()),
            None,
            "{injected}"
        );
    }
    for bad in [
        source.replace("x + 1", "x + 2"),
        source.replace("let a", "let c"),
        source.replace("== 0", "== 1"),
        source.replace("== 10", "== 11"),
    ] {
        assert_eq!(
            expression_location(&bad, &host, bad.find("b + a").unwrap()),
            None
        );
    }
}

#[test]
fn one_sided_range_endpoints_follow_the_authored_comparison() {
    let text =
        "fn f(tag:i64) -> i64 { match tag { ..=-9 | 4.. if tag != 0 => 10, ..2 => 20, _ => 30 } }";
    let host: TokenStream = text.parse().unwrap();
    let source = "fn f(tag:i64) -> i64 { if (tag <= -9 || tag >= 4) && (tag != 0) { 10 } else if tag < 2 { 20 } else { 30 } }";
    for (generated, authored) in [
        ("-9", "-9"),
        ("4) &&", "4.."),
        ("2 { 20", "2 =>"),
        ("30", "30"),
    ] {
        assert_eq!(
            expression_location(source, &host, source.find(generated).unwrap()),
            Some((1, text.find(authored).unwrap() + 1)),
            "{generated}"
        );
    }
    for injected in ["<=", "tag >=", ">=", "< 2"] {
        assert_eq!(
            expression_location(source, &host, source.find(injected).unwrap()),
            None,
            "{injected}"
        );
    }
    for broken in [
        source.replace("<=", "<"),
        source.replace(">=", ">"),
        source.replace("< 2", "<= 2"),
    ] {
        assert_eq!(
            expression_location(&broken, &host, broken.find("30").unwrap()),
            None
        );
    }
}

#[test]
fn scalar_extrema_methods_map_chains_and_arguments_without_injected_commas() {
    let text = "fn f(x:i64) -> i64 { x.min(missing).abs() }";
    let host: TokenStream = text.parse().unwrap();
    let source = "fn f(x:i64) -> i64 { i64_abs (i64_min (x , missing)) }";
    for (spx, rust) in [
        ("i64_abs", "abs"),
        ("i64_min", "min"),
        ("missing", "missing"),
        ("x ,", "x.min"),
    ] {
        assert_eq!(
            expression_location(source, &host, source.find(spx).unwrap()),
            Some((1, text.find(rust).unwrap() + 1)),
            "{spx}"
        );
    }
    assert_eq!(
        expression_location(source, &host, source.find(',').unwrap()),
        None
    );
}

#[test]
fn contract_match_maps_selector_range_guard_and_arm_only() {
    let text = "fn f(x:i64, enabled:bool) -> i64 requires (match x { ..0 => enabled, _ => true }) ensures (match x { ..0 => result == -1, 0..=9 if enabled => result == 42, _ => result == 0 }) { 0 }";
    let host: TokenStream = text.parse().unwrap();
    let source = "fn f(x:i64, enabled:bool) -> i64 requires (if x < 0 { enabled } else { true }) ensures (if x < 0 { result == -1 } else if (x >= 0 && x <= 9) && (enabled) { result == 42 } else { result == 0 }) { 0 }";
    for (generated, authored) in [
        ("x < 0", "x { ..0"),
        ("0 { enabled", "0 => enabled"),
        ("enabled }", "enabled, _"),
        ("-1", "-1"),
        ("9) &&", "9 if"),
        ("enabled) { result", "enabled => result"),
        ("42", "42"),
    ] {
        assert_eq!(
            expression_location(source, &host, source.find(generated).unwrap()),
            Some((1, text.find(authored).unwrap() + 1)),
            "{generated}"
        );
    }
    for injected in ["if x", "< 0", ">=", "&& x", "else if"] {
        assert_eq!(
            expression_location(source, &host, source.find(injected).unwrap()),
            None,
            "{injected}"
        );
    }
    let bad = source.replace("x <= 9", "x < 9");
    assert_eq!(
        expression_location(&bad, &host, bad.find("42").unwrap()),
        None
    );
}

#[test]
fn membership_locations_preserve_selector_endpoints_and_guard() {
    let text = "fn f(tag:i64, enabled:bool) -> bool { matches!(tag, 1..=4 | 7 if enabled) }";
    let host: TokenStream = text.parse().unwrap();
    let source =
        "fn f(tag:i64, enabled:bool) -> bool { ((tag >= 1 && tag <= 4 || tag == 7) && (enabled)) }";
    for (generated, authored) in [
        ("tag >=", "tag, 1"),
        ("1 &&", "1.."),
        ("4 ||", "4 |"),
        ("7)", "7 if"),
        ("enabled))", "enabled)"),
    ] {
        assert_eq!(
            expression_location(source, &host, source.find(generated).unwrap()),
            Some((1, text.find(authored).unwrap() + 1)),
            "{generated}"
        );
    }
    for injected in [">=", "&& tag", "<=", "||", "tag ==", "=="] {
        assert_eq!(
            expression_location(source, &host, source.find(injected).unwrap()),
            None,
            "{injected}"
        );
    }
    for broken in [
        source.replace("tag <= 4", "tag < 4"),
        source.replace("tag == 7", "tag == 8"),
        source.replace("(enabled)", "(false)"),
    ] {
        assert_eq!(
            expression_location(&broken, &host, broken.find("1 &&").unwrap()),
            None
        );
    }
}

#[test]
fn membership_in_a_contract_maps_the_guard_after_method_lowering() {
    let text = "fn f(tag:i64) -> bool ensures (result == matches!(tag, 1.. if tag.abs() > 2,)) { tag > 2 }";
    let host: TokenStream = text.parse().unwrap();
    let source =
        "fn f(tag:i64) -> bool ensures (result == ((tag >= 1) && (i64_abs(tag) > 2))) { tag > 2 }";
    for (generated, authored) in [
        ("tag >=", "tag, 1"),
        ("1)", "1.."),
        ("i64_abs", "abs"),
        ("2)))", "2,"),
    ] {
        assert_eq!(
            expression_location(source, &host, source.find(generated).unwrap()),
            Some((1, text.find(authored).unwrap() + 1)),
            "{generated}"
        );
    }
    let drifted = source.replace("tag >= 1", "tag >= 0");
    assert_eq!(
        expression_location(&drifted, &host, drifted.find("i64_abs").unwrap()),
        None
    );
}

#[test]
fn operand_match_locations_map_authored_tokens_only() {
    let text =
        "fn f(tag:i64, enabled:bool) -> i64 { 2 + (match tag { 1..=4 if enabled => 40, _ => 0 }) }";
    let host: TokenStream = text.parse().unwrap();
    let source = "fn f(tag:i64, enabled:bool) -> i64 { 2 + (if (tag >= 1 && tag <= 4) && (enabled) { 40 } else { 0 }) }";
    for (generated, authored) in [
        ("2 +", "2 +"),
        ("tag >=", "tag {"),
        ("1 &&", "1.."),
        ("4) &&", "4 if"),
        ("enabled) {", "enabled =>"),
        ("40", "40"),
        ("0 })", "0 })"),
    ] {
        assert_eq!(
            expression_location(source, &host, source.find(generated).unwrap()),
            Some((1, text.find(authored).unwrap() + 1)),
            "{generated}"
        );
    }
    for injected in ["if (", ">=", "&& tag", "tag <=", "<=", ") &&", "else"] {
        let offset = source.find(injected).unwrap() + usize::from(injected == ") &&") * 2;
        assert_eq!(
            expression_location(source, &host, offset),
            None,
            "{injected}"
        );
    }
    for broken in [
        source.replace("tag <= 4", "tag < 4"),
        source.replace("(enabled)", "(false)"),
    ] {
        assert_eq!(
            expression_location(&broken, &host, broken.find("40").unwrap()),
            None
        );
    }
}

#[test]
fn tuple_membership_preserves_endpoints_and_selector_locations() {
    let text =
        "fn f(code:i64, n:i64) -> bool { matches!((code, n), (408 | 500..=599, 0..3) | (409, 0)) }";
    let host: TokenStream = text.parse().unwrap();
    let source = "fn f(code:i64, n:i64) -> bool { ((code == 408 || code >= 500 && code <= 599) && n >= 0 && n < 3 || code == 409 && n == 0) }";
    for (generated, authored) in [
        ("code == 408", "code, n"),
        ("599)", "599,"),
        ("n >=", "n),"),
        ("3 ||", "3) |"),
        ("409", "409,"),
    ] {
        assert_eq!(
            expression_location(source, &host, source.find(generated).unwrap()),
            Some((1, text.find(authored).unwrap() + 1)),
            "{generated}"
        );
    }
    for injected in ["code >=", "&&", "n <", "code == 409"] {
        assert_eq!(
            expression_location(source, &host, source.find(injected).unwrap()),
            None
        );
    }
}
