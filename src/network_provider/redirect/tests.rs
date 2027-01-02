//! Deterministic redirect evidence. Scripted senders count every request, and
//! a scripted clock drives the deadline, so no case opens a socket or sleeps.

use std::sync::Arc;

use super::super::deadline::{DeadlinePolicy, ScriptedClock};
use super::super::{FixtureNetworkProvider, NetworkProvider as _};
use super::*;

const SECRET: &str = "s3cr3t-must-not-appear";
const START: &str = "https://a.test/start";

fn authority() -> RedirectAuthority {
    RedirectAuthority::new(&["https://a.test", "https://b.test:8443"], 3).unwrap()
}

fn follow(count: usize) -> RedirectPolicy {
    RedirectPolicy {
        follow: count,
        observe: false,
    }
}

fn redirect_to(location: &str) -> String {
    format!("HTTP/1.1 302 Found\r\nlocation: {location}\r\n\r\n<a href=\"{location}\">moved</a>")
}

/// Replay `replies` in order and return the outcome with every URL requested.
fn run(
    policy: RedirectPolicy,
    replies: &[String],
) -> (Result<RedirectResponse, HttpFailure>, Vec<String>) {
    let mut requests = Vec::new();
    let result = fetch(
        START,
        policy,
        4096,
        &authority(),
        &DeadlinePolicy::default().start(),
        |url, _, _| {
            let reply = replies.get(requests.len()).expect("unexpected request");
            requests.push(url.as_str().to_owned());
            fixture_response(reply.as_bytes())
        },
    );
    (result, requests)
}

#[test]
fn refuse_observe_and_follow_are_distinct_and_make_no_extra_request() {
    let final_reply = "HTTP/1.1 200 OK\r\nx-keep: yes\r\n\r\nok".to_owned();
    let first = redirect_to(&format!("https://b.test:8443/next?token={SECRET}#part"));
    let replies = [first, final_reply];

    let (refused, requests) = run(RedirectPolicy::REFUSE, &replies);
    assert_eq!(refused, Err(HttpFailure::AuthorityDenied));
    assert_eq!(requests, [START]);

    let (observed, requests) = run(RedirectPolicy::OBSERVE, &replies);
    let observed = observed.unwrap();
    assert_eq!(requests, [START]);
    assert!(observed.is_observed_redirect());
    assert_eq!((observed.status, observed.redirect_count), (302, 0));
    assert_eq!(observed.destination_origin, "https://b.test:8443");
    assert!(observed.destination_authorized);
    assert!(observed.headers.is_empty() && observed.body.is_empty());
    let projected = String::from_utf8(observed.canonical_http1_bytes(4096).unwrap()).unwrap();
    assert_eq!(
        projected,
        "HTTP/1.1 302 semaprax\r\nx-semaprax-redirect-count: 0\r\nx-semaprax-destination-origin: https://b.test:8443\r\nx-semaprax-destination-authorized: true\r\nx-semaprax-http-version: 1.1\r\ncontent-length: 0\r\n\r\n"
    );
    assert!(!projected.contains(SECRET) && !format!("{observed:?}").contains(SECRET));

    let (followed, requests) = run(follow(1), &replies);
    let followed = followed.unwrap();
    assert_eq!(requests.len(), 2);
    assert!(!requests[1].contains('#'), "a fragment is never requested");
    assert_eq!((followed.status, followed.redirect_count), (200, 1));
    assert_eq!(followed.destination_origin, "https://b.test:8443");
    assert_eq!(followed.body, b"ok");
    assert!(!format!("{followed:?}").contains(SECRET));
}

#[test]
fn caller_limit_and_host_ceiling_bound_the_chain() {
    let chain = [
        redirect_to("/one"),
        redirect_to("/two"),
        redirect_to("/three"),
    ];
    let (result, requests) = run(follow(2), &chain);
    assert_eq!(result, Err(HttpFailure::AuthorityDenied));
    assert_eq!(requests.len(), 3);
    let then_observe = RedirectPolicy {
        follow: 2,
        observe: true,
    };
    let (result, requests) = run(then_observe, &chain);
    assert_eq!(result.unwrap().redirect_count, 2);
    assert_eq!(requests.len(), 3);

    let (result, requests) = run(follow(4), &chain);
    assert_eq!(result, Err(HttpFailure::ResponseTooLarge));
    assert!(requests.is_empty(), "the host ceiling is checked first");
    assert!(RedirectAuthority::new(&["https://a.test"], MAX_HTTPS_REDIRECTS + 1).is_err());
}

#[test]
fn loops_and_hostile_destinations_stop_before_a_second_request() {
    for (location, expected) in [
        ("/start", HttpFailure::AuthorityDenied),
        ("/start#again", HttpFailure::AuthorityDenied),
        ("https://other.test/", HttpFailure::AuthorityDenied),
        ("https://a.test:444/", HttpFailure::AuthorityDenied),
        ("http://a.test/", HttpFailure::InsecureScheme),
        ("javascript:alert(1)", HttpFailure::InsecureScheme),
        ("https://user:pass@a.test/", HttpFailure::InvalidUrl),
        ("https://[bad/", HttpFailure::InvalidUrl),
        ("\\\\other.test\\x", HttpFailure::InvalidUrl),
        ("/with space", HttpFailure::InvalidUrl),
        ("", HttpFailure::InvalidUrl),
    ] {
        let (result, requests) = run(follow(3), &[redirect_to(location)]);
        assert_eq!(result, Err(expected), "{location}");
        assert_eq!(requests, [START], "{location}");
    }
    for headers in ["", "location: /a\r\nlocation: /b\r\n"] {
        let reply = format!("HTTP/1.1 307 Moved\r\n{headers}\r\n");
        let (result, requests) = run(RedirectPolicy::OBSERVE, &[reply]);
        assert_eq!(result, Err(HttpFailure::InvalidUrl));
        assert_eq!(requests.len(), 1);
    }
    // Observation contacts nobody, so it may report an origin without a grant.
    let (result, requests) = run(
        RedirectPolicy::OBSERVE,
        &[redirect_to("https://other.test/?q=1")],
    );
    let observed = result.unwrap();
    assert_eq!(observed.destination_origin, "https://other.test");
    assert!(!observed.destination_authorized);
    assert_eq!(requests.len(), 1);
}

#[test]
fn one_deadline_covers_every_hop() {
    let clock = Arc::new(ScriptedClock::new());
    let policy = DeadlinePolicy::with_clock(Duration::from_secs(10), clock.clone());
    let mut slices = Vec::new();
    let result = fetch(
        START,
        follow(3),
        4096,
        &authority(),
        &policy.start(),
        |_, _, remaining| {
            slices.push(remaining);
            clock.advance(Duration::from_secs(6));
            fixture_response(redirect_to(&format!("/{}", slices.len())).as_bytes())
        },
    );
    assert_eq!(result, Err(HttpFailure::TransportFailed));
    assert_eq!(slices, [Duration::from_secs(10), Duration::from_secs(4)]);
}

#[test]
fn a_peer_cannot_forge_hide_or_leak_metadata() {
    let reply = format!(
        "HTTP/1.1 200 OK\r\nconnection: x-semaprax-redirect-count\r\nx-semaprax-redirect-count: 9\r\ncontent-location: /?t={SECRET}\r\nrefresh: 0; url=/?t={SECRET}\r\nlocation: /?t={SECRET}\r\n\r\nok"
    );
    let (result, _) = run(RedirectPolicy::REFUSE, &[reply]);
    let response = result.unwrap();
    let bytes = response.canonical_http1_bytes(4096).unwrap();
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert_eq!(text.matches("x-semaprax-redirect-count: ").count(), 1);
    assert!(text.contains("x-semaprax-redirect-count: 0\r\n"));
    assert!(!text.contains(SECRET), "{text}");
    assert!(response.canonical_http1_bytes(bytes.len()).is_ok());
    assert_eq!(
        response.canonical_http1_bytes(bytes.len() - 1),
        Err(HttpFailure::ResponseTooLarge)
    );
}

#[test]
fn fixture_provider_needs_authority_and_keeps_unrequested_entries() {
    let document = serde_json::json!({
        "schema": "semaprax.network-fixture.v3", "connections": [],
        "https": [
            {"url": START, "response": redirect_to("/end")},
            {"url": "https://a.test/end", "response": "HTTP/1.1 200 OK\r\n\r\nok"}
        ]
    })
    .to_string();
    let mut provider = FixtureNetworkProvider::from_json(&document).unwrap();
    assert_eq!(
        provider.https_get_redirect(START, 1, false, 4096),
        Err(HttpFailure::AuthorityDenied)
    );
    provider.set_https_redirect_authority(authority());
    let observed = provider
        .https_get_redirect(START, 0, true, 4096)
        .expect("the denied attempt consumed nothing");
    assert!(observed.starts_with(b"HTTP/1.1 302 semaprax\r\n"));
    assert!(provider.https_get("https://a.test/end", 4096).is_ok());
}
