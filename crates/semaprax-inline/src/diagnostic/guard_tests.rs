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
