//! Externally issued identity tokens through a checked request policy (#4056).
//!
//! Everything here is offline. `external_identity.json` holds public vectors
//! signed by an independent implementation. Tokens signed in this file only
//! add malformed shapes; each table first proves that its control is accepted.
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use semaprax::authentication::identity::{Refusal, RequestPolicy, Verifier};
use semaprax::graph;
use serde_json::Value;
use std::cell::Cell;

const ISSUER: &str = "https://id.example";
const AUDIENCE: &str = "support";
const TYPE: &str = "semaprax-id+jwt";
const VALID_UNTIL: u64 = 300;
const NOW: u64 = 100;
const ENTRY: &str = "app.support.allow";

const SOURCE: &str = r#"module app.support;

@id("app.support.allow")
fn allow(issuer: string, subject: string, audience: string) -> bool
{
    issuer == "https://id.example" && subject == "alice" && audience == "support"
}

@id("app.main")
fn main() -> i64
{
    0
}
"#;
const SIGNATURE: &str = "fn allow(issuer: string, subject: string, audience: string) -> bool\n";
const BODY: &str =
    "    issuer == \"https://id.example\" && subject == \"alice\" && audience == \"support\"\n";

/// Fixtures that must be refused under the default configuration.
const INVALID: [&str; 17] = [
    "issuer",
    "audience",
    "type",
    "alg",
    "unknown_kid",
    "missing_kid",
    "wrong_key",
    "duplicate_sub",
    "duplicate_alg",
    "null_nbf",
    "future_iat",
    "missing_exp",
    "extra_claim",
    "header_array",
    "payload_array",
    "empty_sub",
    "aud_array",
];

fn fixture() -> Value {
    serde_json::from_str(include_str!("external_identity.json")).expect("identity fixture")
}

fn key(name: &str) -> [u8; 32] {
    serde_json::from_value(fixture()[name].clone()).expect("32-byte verifying key")
}

fn token(name: &str) -> String {
    fixture()["tokens"][name]
        .as_str()
        .unwrap_or_else(|| panic!("fixture token {name}"))
        .to_owned()
}

fn configure(
    issuer: &str,
    audience: &str,
    token_type: &str,
    generation: u64,
    valid_until: u64,
    keys: &[(&str, [u8; 32])],
) -> Verifier {
    match Verifier::new(issuer, audience, token_type, generation, valid_until, keys) {
        Ok(verifier) => verifier,
        Err(refusal) => panic!("verifier refused: {refusal:?}"),
    }
}

fn snapshot(generation: u64, keys: &[(&str, [u8; 32])]) -> Verifier {
    configure(ISSUER, AUDIENCE, TYPE, generation, VALID_UNTIL, keys)
}

fn first() -> Verifier {
    snapshot(1, &[("a", key("a"))])
}

fn compile(source: &str) -> RequestPolicy {
    match RequestPolicy::compile(source, ENTRY) {
        Ok(policy) => policy,
        Err(refusal) => panic!("policy refused: {refusal:?}"),
    }
}

/// `SOURCE` with one exact replacement, which must apply.
fn edited(from: &str, to: &str) -> String {
    assert!(SOURCE.contains(from), "{from}");
    SOURCE.replace(from, to)
}

/// The refusal of a request, after proving that its handler never ran.
fn refused(
    policy: &RequestPolicy,
    verifier: &Verifier,
    token: &str,
    generation: u64,
    now: u64,
) -> Option<Refusal> {
    let called = Cell::new(false);
    let result = policy.handle(verifier, token, generation, now, |_| called.set(true));
    assert_eq!(called.get(), result.is_ok(), "handler and result disagree");
    result.err()
}

fn sign(signer: &SigningKey, header: &str, payload: &str) -> String {
    let input = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(header),
        URL_SAFE_NO_PAD.encode(payload)
    );
    let signature = signer.sign(input.as_bytes()).to_bytes();
    format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature))
}

#[test]
fn verified_claims_reach_the_handler_once() {
    let (verifier, policy) = (first(), compile(SOURCE));
    let calls = Cell::new(0);
    let reply = policy.handle(&verifier, &token("good"), 1, NOW, |claims| {
        calls.set(calls.get() + 1);
        assert_eq!(claims.issuer(), ISSUER);
        assert_eq!(claims.audience(), AUDIENCE);
        assert_eq!(claims.expires(), 200);
        claims.subject().to_owned()
    });
    assert_eq!(reply, Ok("alice".to_owned()));
    assert_eq!(calls.get(), 1);

    // The optional claim may be absent, and a policy serves many requests.
    for name in ["no_nbf", "good"] {
        assert_eq!(
            refused(&policy, &verifier, &token(name), 1, NOW),
            None,
            "{name}"
        );
    }
}

#[test]
fn every_invalid_fixture_is_refused_before_the_handler() {
    let (verifier, policy) = (first(), compile(SOURCE));
    assert_eq!(refused(&policy, &verifier, &token("good"), 1, NOW), None);

    let trusted = VerifyingKey::from_bytes(&key("a")).unwrap();
    for name in INVALID {
        let token = token(name);
        // Only `wrong_key` has a bad signature; the other refusals must come
        // from the header or claim checks.
        let (input, signature) = token.rsplit_once('.').unwrap();
        let signature = URL_SAFE_NO_PAD.decode(signature).unwrap();
        let signature = Signature::from_slice(&signature).unwrap();
        assert_eq!(
            trusted.verify_strict(input.as_bytes(), &signature).is_ok(),
            name != "wrong_key",
            "{name}"
        );
        assert_eq!(
            verifier.verify(&token, 1, NOW).err(),
            Some(Refusal::Invalid),
            "{name}"
        );
        assert_eq!(
            refused(&policy, &verifier, &token, 1, NOW),
            Some(Refusal::Invalid),
            "{name}"
        );
    }
}

#[test]
fn compact_form_is_strict_and_bounded() {
    let verifier = first();
    let good = token("good");
    assert!(verifier.verify(&good, 1, NOW).is_ok());
    let parts: Vec<&str> = good.split('.').collect();
    let [header, payload, signature] = parts[..] else {
        panic!("three segments");
    };
    // The last character of a 64-byte signature carries four zero pad bits.
    let (rest, last) = signature.split_at(signature.len() - 1);
    let padded = char::from(last.as_bytes()[0] + 1);
    let denied = token("denied");
    let other_payload = denied.split('.').nth(1).unwrap();

    for (case, token) in [
        ("empty", String::new()),
        ("empty segments", "..".to_owned()),
        ("two segments", format!("{header}.{payload}")),
        ("empty signature", format!("{header}.{payload}.")),
        ("four segments", format!("{good}.{signature}")),
        ("padding", format!("{good}=")),
        ("leading space", format!(" {good}")),
        ("trailing newline", format!("{good}\n")),
        ("bearer prefix", format!("Bearer {good}")),
        ("short signature", format!("{header}.{payload}.{rest}")),
        (
            "nonzero pad bits",
            format!("{header}.{payload}.{rest}{padded}"),
        ),
        (
            "substituted payload",
            format!("{header}.{other_payload}.{signature}"),
        ),
        ("oversized", "a".repeat(1537)),
        ("large", "a".repeat(1 << 20)),
    ] {
        assert_eq!(
            verifier.verify(&token, 1, NOW).err(),
            Some(Refusal::Invalid),
            "{case}"
        );
    }
}

#[test]
fn signed_hostile_json_is_refused() {
    const HEADER: &str = r#"{"alg":"Ed25519","typ":"semaprax-id+jwt","kid":"local"}"#;
    const PAYLOAD: &str = r#"{"iss":"https://id.example","sub":"alice","aud":"support","iat":80,"nbf":100,"exp":200}"#;
    let signer = SigningKey::from_bytes(&[7; 32]);
    let verifier = snapshot(1, &[("local", signer.verifying_key().to_bytes())]);
    let check = |header: &str, payload: &str| {
        verifier
            .verify(&sign(&signer, header, payload), 1, NOW)
            .err()
    };
    assert_eq!(check(HEADER, PAYLOAD), None, "control");

    for (from, to) in [
        (r#""Ed25519""#, r#""EdDSA""#),
        (r#""Ed25519""#, r#""ed25519""#),
        (r#""Ed25519""#, r#""none""#),
        (r#""Ed25519""#, r#""HS256""#),
        (r#""Ed25519""#, r#"["Ed25519"]"#),
        (r#""semaprax-id+jwt""#, r#""SEMAPRAX-ID+JWT""#),
        (r#""typ":"semaprax-id+jwt","#, ""),
        (r#""alg":"Ed25519","#, ""),
        (r#""kid":"local""#, r#""kid":"LOCAL""#),
        (r#""kid":"local""#, r#""kid":null"#),
        (r#""kid":"local""#, r#""kid":"local","\u006bid":"local""#),
        (r#""kid":"local""#, r#""kid":"local","crit":[]"#),
        (r#""kid":"local""#, r#""kid":"local","jwk":{}"#),
        (r#""kid":"local"}"#, r#""kid":"local"} {}"#),
    ] {
        assert!(HEADER.contains(from), "{from}");
        assert_eq!(
            check(&HEADER.replace(from, to), PAYLOAD),
            Some(Refusal::Invalid),
            "{to}"
        );
    }

    for (from, to) in [
        (r#""sub":"alice""#, r#""sub":"alice","\u0073ub":"alice""#),
        (r#""sub":"alice""#, r#""sub":"al\u0000ice""#),
        (r#""sub":"alice""#, r#""sub":"al\nice""#),
        (r#""sub":"alice""#, r#""sub":7"#),
        (r#""sub":"alice","#, ""),
        (r#""iss":"https://id.example","#, ""),
        (r#""https://id.example""#, r#""https://id.example/""#),
        (r#""aud":"support","#, ""),
        (r#""iat":80,"#, ""),
        (r#""iat":80"#, r#""iat":-1"#),
        (r#""nbf":100"#, r#""nbf":"100""#),
        (r#""exp":200"#, r#""exp":"200""#),
        (r#""exp":200"#, r#""exp":200.5"#),
        (r#""exp":200"#, r#""exp":null"#),
        (r#""exp":200"#, r#""exp":18446744073709551616"#),
        (r#""exp":200"#, r#""exp":200,"exp":250"#),
        (r#""exp":200}"#, r#""exp":200}x"#),
    ] {
        assert!(PAYLOAD.contains(from), "{from}");
        assert_eq!(
            check(HEADER, &PAYLOAD.replace(from, to)),
            Some(Refusal::Invalid),
            "{to}"
        );
    }

    let long = PAYLOAD.replace("alice", &"a".repeat(1200));
    assert_eq!(check(HEADER, &long), Some(Refusal::Invalid), "long subject");
}

#[test]
fn time_boundaries_are_exact() {
    let verifier = first();
    for (name, now, accepted) in [
        ("good", 99, false),   // before nbf
        ("good", 100, true),   // nbf is inclusive
        ("good", 199, true),   // last valid second
        ("good", 200, false),  // exp is exclusive
        ("no_nbf", 79, false), // before iat
        ("no_nbf", 80, true),  // iat is inclusive
    ] {
        let expected = (!accepted).then_some(Refusal::Invalid);
        assert_eq!(
            verifier.verify(&token(name), 1, now).err(),
            expected,
            "{name} at {now}"
        );
    }
}

#[test]
fn stale_snapshots_refuse_valid_tokens() {
    let policy = compile(SOURCE);
    let good = token("good");
    let verifier = configure(ISSUER, AUDIENCE, TYPE, 1, 150, &[("a", key("a"))]);
    assert_eq!(refused(&policy, &verifier, &good, 1, 149), None);
    assert_eq!(
        refused(&policy, &verifier, "malformed", 2, NOW),
        Some(Refusal::Stale)
    );
    for (generation, now) in [(1, 150), (1, 151), (0, NOW), (2, NOW), (u64::MAX, NOW)] {
        assert_eq!(
            refused(&policy, &verifier, &good, generation, now),
            Some(Refusal::Stale),
            "generation {generation} at {now}"
        );
    }
}

#[test]
fn key_rotation_replaces_the_whole_snapshot() {
    let policy = compile(SOURCE);
    let (good, rotated) = (token("good"), token("rotated"));
    let old = first();
    assert_eq!(refused(&policy, &old, &good, 1, NOW), None);
    assert_eq!(
        refused(&policy, &old, &rotated, 1, NOW),
        Some(Refusal::Invalid)
    );

    // An overlap is explicit: the new snapshot lists both keys.
    let overlap = snapshot(2, &[("a", key("a")), ("b", key("b"))]);
    assert_eq!(refused(&policy, &overlap, &good, 2, NOW), None);
    assert_eq!(refused(&policy, &overlap, &rotated, 2, NOW), None);

    // Without it the retired key stops working with the replacement.
    let new = snapshot(2, &[("b", key("b"))]);
    assert_eq!(refused(&policy, &new, &rotated, 2, NOW), None);
    assert_eq!(
        refused(&policy, &new, &good, 2, NOW),
        Some(Refusal::Invalid)
    );

    // The old snapshot is stale once the host moved on, and a new one is not
    // usable before that.
    assert_eq!(refused(&policy, &old, &good, 2, NOW), Some(Refusal::Stale));
    assert_eq!(
        refused(&policy, &new, &rotated, 1, NOW),
        Some(Refusal::Stale)
    );

    // A key identifier selects one key; no other key is tried.
    let swapped = snapshot(2, &[("a", key("b")), ("b", key("a"))]);
    for token in [&good, &rotated] {
        assert_eq!(
            refused(&policy, &swapped, token, 2, NOW),
            Some(Refusal::Invalid)
        );
    }
}

#[test]
fn another_configured_trust_domain_refuses_the_token() {
    let (good, keys) = (token("good"), [("a", key("a"))]);
    for (issuer, audience, token_type) in [
        ("https://other.example", AUDIENCE, TYPE),
        (ISSUER, "billing", TYPE),
        (ISSUER, AUDIENCE, "at+jwt"),
    ] {
        let verifier = configure(issuer, audience, token_type, 1, VALID_UNTIL, &keys);
        assert_eq!(
            verifier.verify(&good, 1, NOW).err(),
            Some(Refusal::Invalid),
            "{issuer} {audience} {token_type}"
        );
    }
}

#[test]
fn verifier_configuration_is_closed() {
    let (a, b) = (key("a"), key("b"));
    let configuration = |issuer: &str, audience: &str, token_type: &str, generation, keys: &[_]| {
        Verifier::new(issuer, audience, token_type, generation, VALID_UNTIL, keys).err()
    };
    let one = [("a", a)];
    assert_eq!(
        Verifier::new(ISSUER, AUDIENCE, TYPE, 1, 0, &one).err(),
        Some(Refusal::Configuration)
    );
    assert_eq!(configuration(ISSUER, AUDIENCE, TYPE, 1, &one), None);
    for (case, issuer, audience, token_type, generation) in [
        ("issuer", "", AUDIENCE, TYPE, 1),
        ("issuer control", "https://id.example\n", AUDIENCE, TYPE, 1),
        ("audience", ISSUER, "", TYPE, 1),
        ("audience control", ISSUER, "sup\0port", TYPE, 1),
        ("type", ISSUER, AUDIENCE, "", 1),
        ("generation", ISSUER, AUDIENCE, TYPE, 0),
    ] {
        assert_eq!(
            configuration(issuer, audience, token_type, generation, &one),
            Some(Refusal::Configuration),
            "{case}"
        );
    }

    // `02` followed by zeros is not a point on the curve.
    let mut off_curve = [0; 32];
    off_curve[0] = 2;
    let (longest, too_long) = ("k".repeat(64), "k".repeat(65));
    assert_eq!(
        configuration(ISSUER, AUDIENCE, TYPE, 1, &[(longest.as_str(), a)]),
        None
    );
    for (case, keys) in [
        ("no keys", vec![]),
        ("weak key", vec![("a", [0; 32])]),
        ("empty id", vec![("", a)]),
        ("long id", vec![(too_long.as_str(), a)]),
        ("space in id", vec![("a b", a)]),
        ("control in id", vec![("a\n", a)]),
        ("non-ASCII id", vec![("\u{430}", a)]),
        ("duplicate id", vec![("a", a), ("a", b)]),
        ("duplicate key", vec![("a", a), ("b", a)]),
        ("invalid key", vec![("a", off_curve)]),
    ] {
        assert_eq!(
            configuration(ISSUER, AUDIENCE, TYPE, 1, &keys),
            Some(Refusal::Configuration),
            "{case}"
        );
    }

    let names: Vec<String> = (1..=17).map(|index| format!("k{index}")).collect();
    let many: Vec<(&str, [u8; 32])> = names
        .iter()
        .zip(1u8..)
        .map(|(name, seed)| {
            let signer = SigningKey::from_bytes(&[seed; 32]);
            (name.as_str(), signer.verifying_key().to_bytes())
        })
        .collect();
    assert_eq!(configuration(ISSUER, AUDIENCE, TYPE, 1, &many[..16]), None);
    assert_eq!(
        configuration(ISSUER, AUDIENCE, TYPE, 1, &many),
        Some(Refusal::Configuration)
    );
}

#[test]
fn policy_admission_refuses_every_other_shape() {
    let constant = edited(BODY, "    true\n");
    // These programs are valid, so only the policy admission refuses them.
    for (case, source) in [
        (
            "swapped claims",
            constant.replace(
                "issuer: string, subject: string",
                "subject: string, issuer: string",
            ),
        ),
        (
            "missing parameter",
            constant.replace(", audience: string", ""),
        ),
        (
            "extra parameter",
            constant.replace("audience: string", "audience: string, role: string"),
        ),
        (
            "scalar parameter",
            constant.replace("subject: string", "subject: i64"),
        ),
        (
            "bytes cannot stand in for text",
            constant.replace("subject: string", "subject: own Bytes"),
        ),
        (
            "result type",
            constant
                .replace("-> bool", "-> i64")
                .replace("    true\n", "    1\n"),
        ),
        (
            "effect",
            constant
                .replace(
                    "module app.support;\n",
                    "module app.support;\n\npermit { clock.read }\n",
                )
                .replace("-> bool\n", "-> bool\n    uses { clock.read }\n"),
        ),
    ] {
        assert_ne!(source, constant, "{case} must change the program");
        if let Err(diagnostics) = semaprax::check(&source, "policy.spx") {
            panic!("{case} must be a valid program: {diagnostics:?}");
        }
        assert_eq!(
            RequestPolicy::compile(&source, ENTRY).err(),
            Some(Refusal::Configuration),
            "{case}"
        );
    }
    let oversized = format!("{SOURCE}//{}", "x".repeat(65536));
    for (source, entry) in [
        (oversized.as_str(), ENTRY),
        ("module broken; fn", ENTRY),
        (SOURCE, ""),
        (SOURCE, "app.absent"),
        (SOURCE, "allow"),
        (SOURCE, "app.main"),
    ] {
        assert_eq!(
            RequestPolicy::compile(source, entry).err(),
            Some(Refusal::Configuration),
            "{entry}"
        );
    }
}

#[test]
fn a_false_or_failed_policy_denies_before_the_handler() {
    let verifier = first();
    // The token itself is valid; only the policy refuses this subject.
    let denied = token("denied");
    let claims = verifier.verify(&denied, 1, NOW).expect("valid token");
    assert_eq!(claims.subject(), "bob");
    assert_eq!(
        refused(&compile(SOURCE), &verifier, &denied, 1, NOW),
        Some(Refusal::Denied)
    );

    let spin = "@id(\"app.support.spin\")\nfn spin() -> bool\n{\n    let mut n = 1;\n    while n > 0 {\n        n = 1;\n    }\n    true\n}\n";
    for (case, source) in [
        ("constant false", edited(BODY, "    false\n")),
        (
            "failed contract",
            edited(SIGNATURE, &format!("{SIGNATURE}    requires false\n")),
        ),
        (
            "exhausted budget",
            format!("{}\n{spin}", edited(BODY, "    spin()\n")),
        ),
    ] {
        let policy = compile(&source);
        for attempt in 0..2 {
            assert_eq!(
                refused(&policy, &verifier, &token("good"), 1, NOW),
                Some(Refusal::Denied),
                "{case}, attempt {attempt}"
            );
        }
        // An unverified token never reaches the policy.
        assert_eq!(
            refused(&policy, &verifier, &token("wrong_key"), 1, NOW),
            Some(Refusal::Invalid),
            "{case}"
        );
    }
}

#[test]
fn policy_source_round_trips_and_projects_to_the_graph() {
    let canonical = semaprax::formatted(SOURCE, "policy.spx").expect("canonical policy");
    assert_eq!(
        semaprax::formatted(&canonical, "policy.spx").unwrap(),
        canonical
    );
    let (verifier, policy) = (first(), compile(&canonical));
    for (name, expected) in [("good", None), ("denied", Some(Refusal::Denied))] {
        assert_eq!(
            refused(&policy, &verifier, &token(name), 1, NOW),
            expected,
            "{name}"
        );
    }

    let program = semaprax::check(&canonical, "policy.spx").expect("checked policy");
    let json = graph::to_json(&program).expect("semantic graph");
    assert_eq!(graph::to_json(&program).unwrap(), json);
    assert!(json.contains(ENTRY));
    serde_json::from_str::<Value>(&json).expect("graph JSON");
}

#[test]
fn debug_output_redacts_claims_and_tokens() {
    let verifier = first();
    let good = token("good");
    let claims = verifier.verify(&good, 1, NOW).expect("valid token");
    // Non-vacuity: the claims really hold the values that must not appear.
    assert_eq!(
        (claims.issuer(), claims.subject(), claims.audience()),
        (ISSUER, "alice", AUDIENCE)
    );
    let policy = compile(SOURCE);
    let debug = format!("{claims:?} {claims:#?} {policy:?} {verifier:?}");
    let failure = format!(
        "{:?} {:?}",
        verifier.verify(&token("wrong_key"), 1, NOW).err(),
        verifier.verify(&good, 2, NOW).err()
    );
    assert_eq!(failure, "Some(Invalid) Some(Stale)");
    for secret in [ISSUER, "alice", AUDIENCE]
        .into_iter()
        .chain(good.split('.'))
    {
        assert!(!debug.contains(secret), "{debug}");
    }
}
