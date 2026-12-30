#![forbid(unsafe_code)]

#[path = "session_client/binding.rs"]
mod binding;
#[path = "../session_reader.rs"]
mod reader;
#[path = "../session_web.rs"]
mod web;

use std::io::{self, Write};
use web::client::{sessions, Error, SendError};

const ENDED: &[u8] =
    br#"{"error":"sessions ended; restart repairs persistence mirrors","committed":true}"#;
const OTHERS_ENDED: &[u8] =
    br#"{"error":"other sessions ended; restart repairs persistence mirrors","committed":true}"#;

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
            sessions::end_others(invalid),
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
    let others = sessions::end_others(&pin).unwrap();
    assert_eq!(others.method(), "DELETE");
    assert_eq!(others.path(), "/api/session/others");
    assert_eq!(others.body(), None);
    assert_eq!(others.expected_status(), 204);
    for header in [
        review.session_header(),
        read.session_header(),
        delete.session_header(),
        others.session_header(),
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
    assert_eq!(
        others.decode(503, OTHERS_ENDED),
        Err(Error::OtherSessionsEnded)
    );
    assert_eq!(delete.decode(503, OTHERS_ENDED), Err(Error::Status(503)));
    assert_eq!(others.decode(503, ENDED), Err(Error::Status(503)));
    assert_eq!(others.decode(503, br#"{"error":"mutation committed; persistence mirror recovery required","committed":true}"#), Err(Error::Status(503)));
    assert_eq!(others.decode(503, br#"{"error":"other sessions ended; restart repairs persistence mirrors","committed":false}"#), Err(Error::Status(503)));
    assert_eq!(others.decode(503, br#"{"error":"other sessions ended; restart repairs persistence mirrors","committed":true,"extra":0}"#), Err(Error::Status(503)));
    assert_eq!(others.decode(204, b" "), Err(Error::InvalidResponse));
    assert_eq!(others.decode(204, b""), Ok(()));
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

fn check_outgoing() {
    use std::future::Future;
    use std::task::{Context, Poll, Waker};
    use web::client::Response;

    let pin = "a".repeat(64);
    let other = "b".repeat(64);
    let tag = "c".repeat(64);
    let source = ("X-Semaprax-Source", web::SOURCE_DIGEST);
    let projection = ("X-Semaprax-Projection", web::PROJECTION_DIGEST);
    let session = ("X-Semaprax-Session", pin.as_str());
    let guard = ("X-Semaprax-If-Row", tag.as_str());

    let invalid = reader::task::list().send_with::<reader::client::Error>(|out| {
        out.with_session("bad")?;
        panic!("invalid session was accepted")
    });
    assert!(matches!(
        invalid,
        Err(reader::client::SendError::Transport(
            reader::client::Error::InvalidSession
        ))
    ));
    let conflict = sessions::review(&pin).unwrap().send_with::<Error>(|out| {
        let bound = out.with_session(&pin)?;
        assert!(bound.headers().eq([source, projection, session]));
        bound.with_session(&other)?;
        panic!("a session request was rebound")
    });
    assert!(matches!(
        conflict,
        Err(SendError::Transport(Error::InvalidSession))
    ));

    let snapshot = web::task::snapshot_with(1, |out| {
        let bound = out.with_session(&pin)?.with_session(&pin)?;
        assert_eq!(bound.method, "GET");
        assert_eq!(bound.path, "/api/task/1");
        assert!(bound.headers().eq([source, projection, session]));
        Ok::<_, Error>(Response {
            status: 200,
            body: br#"{"id":1,"title":"Estimate","points":2,"stage":"Open","review":"Open"}"#
                .to_vec(),
            row: Some(tag.clone()),
            source_mismatch: None,
        })
    })
    .unwrap();
    let mut fields = snapshot.fields();
    fields.points = 3;
    let send = snapshot
        .replace(&fields)
        .unwrap()
        .send_with_async(async |out| {
            let bound = out.with_session(&pin)?;
            assert_eq!(bound.method, "PUT");
            assert_eq!(bound.path, "/api/task/1");
            assert!(bound.headers().eq([source, projection, guard, session]));
            let body: serde_json::Value = serde_json::from_slice(bound.body.unwrap()).unwrap();
            assert_eq!(body["points"], 3);
            Ok::<_, Error>(Response {
                status: 200,
                body: br#"{"id":1,"title":"Estimate","points":3,"stage":"Open","review":"Open"}"#
                    .to_vec(),
                row: None,
                source_mismatch: None,
            })
        });
    let mut cx = Context::from_waker(Waker::noop());
    assert!(matches!(std::pin::pin!(send).poll(&mut cx), Poll::Ready(Ok(row)) if row.points == 3));
}

fn check_password() {
    use std::future::Future;
    use std::task::{Context, Poll, Waker};
    use web::client::{sessions::change_password, Response};

    let pin = "b".repeat(64);
    let current = "😀🚀";
    let next = "雪雪é";
    assert!(matches!(
        change_password("bad", "", ""),
        Err(Error::InvalidSession)
    ));
    for (old, new) in [("😀雪", next), (current, "😀雪"), (current, current)] {
        assert!(matches!(
            change_password(&pin, old, new),
            Err(Error::InvalidBody)
        ));
    }
    // Count encoded bytes including escapes and the two JSON member names.
    let overhead = change_password(&pin, current, next)
        .unwrap()
        .body()
        .unwrap()
        .len()
        - next.len();
    let limit = 1 << 20;
    let fits = "x".repeat(limit - overhead);
    assert_eq!(
        change_password(&pin, current, &fits)
            .unwrap()
            .body()
            .unwrap()
            .len(),
        limit
    );
    let escaped = fits.replacen('x', "\"", 1);
    assert!(matches!(
        change_password(&pin, current, &escaped),
        Err(Error::BodyTooLarge)
    ));

    let changed =
        br#"{"error":"mutation committed; persistence mirror recovery required","committed":true}"#;
    let request = change_password(&pin, current, next).unwrap();
    assert_eq!(request.expected_status(), 204);
    assert_eq!(request.decode(204, b" "), Err(Error::InvalidResponse));
    assert_eq!(request.decode(503, changed), Err(Error::PasswordChanged));
    for body in [
        ENDED,
        OTHERS_ENDED,
        b"",
        br#"{"committed":true}"#,
        br#"{"error":"other","committed":true}"#,
        br#"{"error":"mutation committed; persistence mirror recovery required","committed":true,"committed":true}"#,
        br#"{"error":"mutation committed; persistence mirror recovery required","committed":false}"#,
        br#"{"error":"mutation committed; persistence mirror recovery required","committed":true,"extra":1}"#,
    ] {
        assert_eq!(request.decode(503, body), Err(Error::Status(503)));
    }
    assert_eq!(request.decode(500, changed), Err(Error::Status(500)));
    assert_eq!(
        sessions::end_all(&pin).unwrap().decode(503, changed),
        Err(Error::Status(503))
    );
    let send = request.send_with_async(async |out| {
        assert_eq!(out.method, "POST");
        assert_eq!(out.path, "/api/session/password");
        assert!(out.session == Some(("X-Semaprax-Session", pin.as_str())));
        assert!(out.row.is_none());
        let body = serde_json::json!({"current_password":current,"new_password":next});
        assert!(out.body.unwrap() == body.to_string().as_bytes());
        Ok::<_, ()>(Response {
            status: 503,
            body: changed.to_vec(),
            row: None,
            source_mismatch: None,
        })
    });
    let mut cx = Context::from_waker(Waker::noop());
    assert!(matches!(
        std::pin::pin!(send).poll(&mut cx),
        Poll::Ready(Err(SendError::Client(Error::PasswordChanged)))
    ));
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
            assert_eq!(out.body.is_some(), out.method == "POST");
            let frame = (
                out.method,
                out.path,
                out.headers().collect::<Vec<_>>(),
                out.body.map(|bytes| std::str::from_utf8(bytes).unwrap()),
            );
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

fn writer_with_csrf(
    out: web::client::Outgoing<'_>,
    csrf: (&str, &str),
) -> io::Result<web::client::Response> {
    let mut headers = out.headers().collect::<Vec<_>>();
    headers.push(csrf);
    let frame = (
        out.method,
        out.path,
        headers,
        out.body.map(|bytes| std::str::from_utf8(bytes).unwrap()),
    );
    writeln!(io::stdout(), "{}", serde_json::to_string(&frame)?)?;
    io::stdout().flush()?;
    let (status, body): (u16, String) = serde_json::from_str(&receive()?)?;
    Ok(web::client::Response {
        status,
        body: body.into_bytes(),
        row: None,
        source_mismatch: None,
    })
}

fn ticket_scenario() {
    use web::{enums::Stage, task};

    let [pin]: [String; 1] = serde_json::from_str(&receive().unwrap()).unwrap();
    let mut token = String::new();
    let (csrf, ticket) = task::prepare_create()
        .send_with::<io::Error>(|out| {
            let out = out.with_session(&pin).unwrap();
            let frame = (
                out.method,
                out.path,
                out.headers().collect::<Vec<_>>(),
                out.body.map(|bytes| std::str::from_utf8(bytes).unwrap()),
            );
            writeln!(io::stdout(), "{}", serde_json::to_string(&frame)?)?;
            io::stdout().flush()?;
            let (status, body, tickets): (u16, String, Vec<String>) =
                serde_json::from_str(&receive()?)?;
            if tickets.len() == 1 {
                token = tickets[0].clone();
            }
            Ok((
                web::client::Response {
                    status,
                    body: body.into_bytes(),
                    row: None,
                    source_mismatch: None,
                },
                tickets,
            ))
        })
        .unwrap();
    assert!(task::create_ticket(&token).is_ok());
    assert_eq!(task::CREATE_FOR, ("X-Semaprax-Create-For", "task"));
    let status = ticket.status();
    assert_eq!(status.method(), "GET");
    assert_eq!(status.path(), "/api/task/once");
    assert_eq!(status.body(), None);
    assert!(status.header() == (web::client::CREATE_TICKET_HEADER, token.as_str()));
    assert_eq!(status.decode(200, br#"{"committed":false}"#), Ok(false));
    assert_eq!(status.decode(200, br#"{"committed":true}"#), Ok(true));
    for bad in [
        b"".as_slice(),
        br#"{}"#,
        br#"{"committed":"true"}"#,
        br#"{"committed":true,"committed":false}"#,
        br#"{"committed":true,"extra":0}"#,
        b"true",
    ] {
        assert_eq!(status.decode(200, bad), Err(Error::InvalidResponse));
    }
    assert_eq!(status.decode(401, b""), Err(Error::Status(401)));
    assert_eq!(status.decode(409, b""), Err(Error::Status(409)));
    use std::{
        future::Future,
        task::{Context, Poll, Waker},
    };
    for bad in [
        "",
        &token[..111],
        &"A".repeat(112),
        &"0".repeat(113),
        &"g".repeat(112),
    ] {
        assert!(matches!(
            task::create_ticket(bad),
            Err(Error::InvalidResponse)
        ));
    }
    let fields = task::Fields {
        title: "Ticketed".into(),
        points: 3,
        stage: Stage::Open,
        review: Stage::Open,
    };
    assert!(!ticket
        .status()
        .send_with(|out| writer(out.with_session(&pin).unwrap()))
        .unwrap());
    let stale = if pin == "f".repeat(64) {
        "e".repeat(64)
    } else {
        "f".repeat(64)
    };
    assert!(matches!(
        ticket
            .status()
            .send_with(|out| writer(out.with_session(&stale).unwrap())),
        Err(SendError::Client(Error::Status(401)))
    ));
    let bogus = task::create_ticket(&"0".repeat(112)).unwrap();
    assert!(matches!(
        bogus
            .status()
            .send_with(|out| writer(out.with_session(&pin).unwrap())),
        Err(SendError::Client(Error::Status(409)))
    ));
    let first = ticket
        .create(&fields)
        .unwrap()
        .send_with(|out| writer_with_csrf(out.with_session(&pin).unwrap(), csrf.header()))
        .unwrap();
    assert_eq!(first.title, "Ticketed");
    assert_eq!(first.points, 3);
    let checked = ticket
        .status()
        .send_with_async(async |out| writer(out.with_session(&pin).unwrap()));
    let mut cx = Context::from_waker(Waker::noop());
    assert!(matches!(
        std::pin::pin!(checked).poll(&mut cx),
        Poll::Ready(Ok(true))
    ));
    let second = ticket
        .create(&fields)
        .unwrap()
        .send_with_async(async |out| {
            assert!(out.row.is_none());
            assert!(out.create_ticket == Some((web::client::CREATE_TICKET_HEADER, token.as_str())));
            writer_with_csrf(out.with_session(&pin).unwrap(), csrf.header())
        });
    let mut cx = Context::from_waker(Waker::noop());
    assert!(matches!(
        std::pin::pin!(second).poll(&mut cx),
        Poll::Ready(Err(SendError::Client(Error::Status(409))))
    ));
}

fn login_scenario() {
    use std::{
        future::Future,
        task::{Context, Poll, Waker},
    };
    let [login, password]: [String; 2] = serde_json::from_str(&receive().unwrap()).unwrap();
    let csrf = web::client::csrf().send_with(writer).unwrap();
    let account = sessions::sign_in(&login, &password)
        .unwrap()
        .send_with(|out| writer_with_csrf(out, csrf.header()))
        .unwrap();
    assert!(account.id == 1 && account.login == login);
    let [expected_pin]: [String; 1] = serde_json::from_str(&receive().unwrap()).unwrap();
    let pending = reader::client::sessions::discover_with_async::<io::Error>(async |out| {
        let frame = (
            out.method,
            out.path,
            out.headers().collect::<Vec<_>>(),
            out.body.map(|bytes| std::str::from_utf8(bytes).unwrap()),
        );
        writeln!(io::stdout(), "{}", serde_json::to_string(&frame)?)?;
        io::stdout().flush()?;
        let (status, body, headers): (u16, String, Vec<(String, String)>) =
            serde_json::from_str(&receive()?)?;
        Ok((
            reader::client::Response {
                status,
                body: body.into_bytes(),
                row: None,
                source_mismatch: None,
            },
            headers,
        ))
    });
    let mut cx = Context::from_waker(Waker::noop());
    let discovery = match std::pin::pin!(pending).poll(&mut cx) {
        Poll::Ready(Ok(value)) => value,
        _ => panic!("discovery did not complete"),
    };
    assert!(discovery.account().id == 1 && discovery.account().login == login);
    let binding = discovery.for_account(1, &login).unwrap();
    assert!(binding.pin() == expected_pin);
}

fn current_scenario() {
    let [pin, ms, stale]: [String; 3] = serde_json::from_str(&receive().unwrap()).unwrap();
    let binding = sessions::Binding::from_headers(
        200,
        [
            ("X-Semaprax-Session", pin.as_str()),
            ("X-Semaprax-Session-Remaining-Ms", ms.as_str()),
        ],
    )
    .unwrap();
    assert!(binding.pin() == pin);
    assert_eq!(
        binding.remaining_at_check(),
        std::time::Duration::from_millis(ms.parse().unwrap())
    );
    assert!(matches!(
        sessions::end_current(&stale).unwrap().send_with(writer),
        Err(SendError::Client(Error::Status(401)))
    ));
    assert!(matches!(
        sessions::end_current(binding.pin())
            .unwrap()
            .send_with(writer),
        Err(SendError::Client(Error::Status(403)))
    ));
    sessions::end_current(binding.pin())
        .unwrap()
        .send_with(writer)
        .unwrap();
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("login") {
        login_scenario();
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("current") {
        current_scenario();
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("ticket") {
        ticket_scenario();
        return;
    }
    binding::check();
    check_contract();
    check_password();
    check_outgoing();
    let [live, stale]: [String; 2] = serde_json::from_str(&receive().unwrap()).unwrap();
    let tasks =
        |pin: &str| reader::task::list().send_with(|out| readonly(out.with_session(pin).unwrap()));
    assert!(matches!(
        tasks(&stale),
        Err(reader::client::SendError::Client(
            reader::client::Error::Status(401)
        ))
    ));
    let rows = tasks(&live).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].id, rows[0].points), (1, 2));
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
    sessions::end_others(&live)
        .unwrap()
        .send_with(writer)
        .unwrap();
    let retained = sessions::review(&live).unwrap().send_with(writer).unwrap();
    assert_eq!(retained.active, 1);
    assert_eq!(retained.issued_at, review.issued_at);
    assert_eq!(retained.expires_at, review.expires_at);
    end(&live).unwrap();
    assert!(matches!(
        sessions::review(&live).unwrap().send_with(writer),
        Err(SendError::Client(Error::Status(401)))
    ));
    let [pin, current, replacement]: [String; 3] =
        serde_json::from_str(&receive().unwrap()).unwrap();
    sessions::change_password(&pin, &current, &replacement)
        .unwrap()
        .send_with(writer)
        .unwrap();
    assert!(matches!(
        sessions::review(&pin).unwrap().send_with(writer),
        Err(SendError::Client(Error::Status(401)))
    ));
}
