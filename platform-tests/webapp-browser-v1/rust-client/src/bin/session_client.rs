#![forbid(unsafe_code)]

#[path = "../session_reader.rs"]
mod reader;
#[path = "../session_web.rs"]
mod web;

use std::io::{self, Write};
use web::client::{sessions, Error, SendError};

const ENDED: &[u8] =
    br#"{"error":"sessions ended; restart repairs persistence mirrors","committed":true}"#;

fn check_contract() {
    let pin = "a".repeat(64);
    for invalid in [
        "",
        &pin[..63],
        &"A".repeat(64),
        &"g".repeat(64),
        &"0".repeat(65),
    ] {
        assert!(matches!(
            sessions::review(invalid),
            Err(Error::InvalidSession)
        ));
        assert!(matches!(
            sessions::end_all(invalid),
            Err(Error::InvalidSession)
        ));
        assert!(matches!(
            reader::client::sessions::review(invalid),
            Err(reader::client::Error::InvalidSession)
        ));
    }
    assert!(web::task::list().session_header().is_none());
    assert!(reader::task::list().session_header().is_none());
    let review = sessions::review(&pin).unwrap();
    let read = reader::client::sessions::review(&pin).unwrap();
    let delete = sessions::end_all(&pin).unwrap();
    for header in [
        review.session_header(),
        read.session_header(),
        delete.session_header(),
    ] {
        assert!(header == Some(("X-Semaprax-Session", pin.as_str())));
    }
    let valid = br#"{"active":1,"issuedAt":0,"expiresAt":28800000}"#;
    assert_eq!(review.decode(200, valid).unwrap().active, 1);
    let largest =
        br#"{"active":9007199254740991,"issuedAt":9007199225940991,"expiresAt":9007199254740991}"#;
    let summary = read.decode(200, largest).unwrap();
    assert_eq!(summary.active, 9_007_199_254_740_991);
    assert_eq!(summary.issued_at, 9_007_199_225_940_991);
    assert_eq!(summary.expires_at, 9_007_199_254_740_991);
    for bad in [
        r#"{"active":0,"issuedAt":1,"expiresAt":28800001}"#,
        r#"{"active":"1","issuedAt":1,"expiresAt":28800001}"#,
        r#"{"active":1.5,"issuedAt":1,"expiresAt":28800001}"#,
        r#"{"active":9007199254740992,"issuedAt":1,"expiresAt":28800001}"#,
        r#"{"active":1,"issuedAt":-1,"expiresAt":28799999}"#,
        r#"{"active":1,"issuedAt":"1","expiresAt":28800001}"#,
        r#"{"active":1,"issuedAt":1,"expiresAt":28800000}"#,
        r#"{"active":1,"issuedAt":9007199254740992,"expiresAt":9007199283540992}"#,
        r#"{"active":1,"issuedAt":1}"#,
        r#"{"active":1,"active":1,"issuedAt":1,"expiresAt":28800001}"#,
        r#"{"active":1,"issuedAt":1,"expiresAt":28800001,"extra":false}"#,
        r#"[1,1,28800001]"#,
    ] {
        assert!(
            matches!(
                review.decode(200, bad.as_bytes()),
                Err(Error::InvalidResponse)
            ),
            "{bad}"
        );
        assert!(
            matches!(
                read.decode(200, bad.as_bytes()),
                Err(reader::client::Error::InvalidResponse)
            ),
            "{bad}"
        );
    }
    assert!(matches!(review.decode(503, ENDED), Err(Error::Status(503))));
    assert_eq!(delete.decode(503, ENDED), Err(Error::SessionsEnded));
    let reordered =
        br#"{"committed":true,"error":"sessions ended; restart repairs persistence mirrors"}"#;
    assert_eq!(delete.decode(503, reordered), Err(Error::SessionsEnded));
    for body in [
        "",
        "not JSON",
        r#"{"committed":true}"#,
        r#"{"error":"other","committed":true}"#,
        r#"{"error":"sessions ended; restart repairs persistence mirrors","committed":"true"}"#,
        r#"{"error":"sessions ended; restart repairs persistence mirrors","committed":true,"extra":0}"#,
    ] {
        assert_eq!(delete.decode(503, body.as_bytes()), Err(Error::Status(503)));
    }
    assert_eq!(delete.decode(204, b" "), Err(Error::InvalidResponse));
    assert_eq!(delete.decode(204, b""), Ok(()));
}

// The parent owns the cookie and CSRF token. Use private pipes only, never
// command-line arguments, diagnostic output or files, for session bindings.
fn receive() -> io::Result<String> {
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(line)
}

macro_rules! transport {
    ($module:ident, $name:ident) => {
        fn $name(out: $module::client::Outgoing<'_>) -> io::Result<$module::client::Response> {
            assert!(out.body.is_none());
            let frame = (out.method, out.path, out.headers().collect::<Vec<_>>());
            writeln!(io::stdout(), "{}", serde_json::to_string(&frame)?)?;
            io::stdout().flush()?;
            let (status, body): (u16, String) = serde_json::from_str(&receive()?)?;
            Ok($module::client::Response {
                status,
                body: body.into_bytes(),
                row: None,
                source_mismatch: None,
            })
        }
    };
}
transport!(web, writer);
transport!(reader, readonly);

fn main() {
    check_contract();
    let [live, stale]: [String; 2] = serde_json::from_str(&receive().unwrap()).unwrap();
    assert!(matches!(
        sessions::review(&stale).unwrap().send_with(writer),
        Err(SendError::Client(Error::Status(401)))
    ));
    let end = |pin: &str| sessions::end_all(pin).unwrap().send_with(writer);
    assert!(matches!(
        end(&stale),
        Err(SendError::Client(Error::Status(401)))
    ));
    assert!(matches!(
        end(&live),
        Err(SendError::Client(Error::Status(403)))
    ));
    let read = reader::client::sessions::review(&live)
        .unwrap()
        .send_with(readonly)
        .unwrap();
    let review = sessions::review(&live).unwrap().send_with(writer).unwrap();
    assert_eq!(read.active, 2);
    assert_eq!(review.active, read.active);
    assert_eq!(review.issued_at, read.issued_at);
    assert_eq!(review.expires_at, read.expires_at);
    assert_eq!(review.expires_at - review.issued_at, 28_800_000);
    end(&live).unwrap();
    assert!(matches!(
        sessions::review(&live).unwrap().send_with(writer),
        Err(SendError::Client(Error::Status(401)))
    ));
}
