use super::{reader, web};
use std::time::Duration;

#[path = "binding/discovery.rs"]
mod discovery;
#[path = "binding/tokens.rs"]
mod tokens;

macro_rules! check_binding {
    ($module:ident) => {{
        use $module::client::{sessions::Binding, Error, Response, SendError};
        let pin = "a".repeat(64);
        let other = "b".repeat(64);
        let headers = [
            ("X-SEMAPRAX-SESSION", pin.as_str()),
            ("x-semaprax-session-remaining-ms", "1000"),
        ];
        let binding = Binding::from_headers(200, headers).unwrap();
        assert_eq!(binding.pin(), pin);
        assert_eq!(binding.remaining_at_check(), Duration::from_millis(1000));
        for invalid in [
            "",
            "0",
            "00",
            "01",
            "-1",
            "+1",
            "1.0",
            "28800001",
            " 1",
            "18446744073709551616",
        ] {
            assert!(
                matches!(
                    Binding::from_headers(
                        200,
                        [
                            ("x-semaprax-session", pin.as_str()),
                            ("x-semaprax-session-remaining-ms", invalid)
                        ]
                    ),
                    Err(Error::InvalidResponse)
                ),
                "{invalid}"
            );
        }
        for invalid in ["", "a", &"A".repeat(64), &"g".repeat(64)] {
            assert!(matches!(
                Binding::from_headers(
                    200,
                    [
                        ("x-semaprax-session", invalid),
                        ("x-semaprax-session-remaining-ms", "1")
                    ]
                ),
                Err(Error::InvalidResponse)
            ));
        }
        assert!(matches!(
            Binding::from_headers(200, [("x-semaprax-session", pin.as_str())]),
            Err(Error::InvalidResponse)
        ));
        assert!(matches!(
            Binding::from_headers(200, [("x-semaprax-session-remaining-ms", "1")]),
            Err(Error::InvalidResponse)
        ));
        assert!(matches!(
            Binding::from_headers(
                200,
                [
                    ("x-semaprax-session", pin.as_str()),
                    ("X-Semaprax-Session", pin.as_str()),
                    ("x-semaprax-session-remaining-ms", "1")
                ]
            ),
            Err(Error::InvalidResponse)
        ));
        assert!(matches!(
            Binding::from_headers(
                200,
                [
                    ("x-semaprax-session", pin.as_str()),
                    ("x-semaprax-session-remaining-ms", "1"),
                    ("X-Semaprax-Session-Remaining-Ms", "1")
                ]
            ),
            Err(Error::InvalidResponse)
        ));
        assert!(matches!(
            Binding::from_headers(401, headers),
            Err(Error::Status(401))
        ));
        let max = Binding::from_headers(
            200,
            [
                ("x-semaprax-session", pin.as_str()),
                ("x-semaprax-session-remaining-ms", "28800000"),
            ],
        )
        .unwrap();
        assert_eq!(max.remaining_at_check(), Duration::from_millis(28_800_000));
        let success = $module::task::list().send_with::<Error>(|out| {
            let bound = binding.bind(out, Duration::from_millis(999))?;
            assert!(bound
                .headers()
                .any(|entry| entry == ("X-Semaprax-Session", pin.as_str())));
            Ok(Response {
                status: 200,
                body: b"[]".to_vec(),
                row: None,
                source_mismatch: None,
            })
        });
        assert!(success.is_ok());
        for elapsed in [Duration::from_millis(1000), Duration::from_millis(1001)] {
            let refused = $module::task::list().send_with::<Error>(|out| {
                binding.bind(out, elapsed)?;
                panic!("expired binding accepted")
            });
            assert!(matches!(
                refused,
                Err(SendError::Transport(Error::InvalidSession))
            ));
        }
        let conflict = $module::task::list().send_with::<Error>(|out| {
            binding.bind(out.with_session(&other)?, Duration::ZERO)?;
            panic!("conflicting binding accepted")
        });
        assert!(matches!(
            conflict,
            Err(SendError::Transport(Error::InvalidSession))
        ));
    }};
}

pub(super) fn check() {
    discovery::check();
    tokens::check();
    check_binding!(web);
    check_binding!(reader);

    use web::client::{sessions, Error};
    let pin = "a".repeat(64);
    assert!(matches!(
        sessions::end_current(""),
        Err(Error::InvalidSession)
    ));
    let current = sessions::end_current(&pin).unwrap();
    assert_eq!(current.method(), "DELETE");
    assert_eq!(current.path(), "/api/session");
    assert_eq!(current.body(), None);
    assert_eq!(current.expected_status(), 204);
    assert_eq!(
        current.session_header(),
        Some(("X-Semaprax-Session", pin.as_str()))
    );
    assert_eq!(current.decode(204, b""), Ok(()));
    assert_eq!(current.decode(204, b" "), Err(Error::InvalidResponse));
    let committed = br#"{"error":"session change committed; restart repairs persistence mirrors"}"#;
    assert_eq!(
        current.decode(503, committed),
        Err(Error::CurrentSessionEnded)
    );
    for bad in [
        b"".as_slice(),
        br#"{"error":"session change committed; restart repairs persistence mirrors","committed":true}"#,
        br#"{"error":"session change committed; restart repairs persistence mirrors","error":"x"}"#,
        br#"["session change committed; restart repairs persistence mirrors"]"#,
        super::ENDED,
        super::OTHERS_ENDED,
    ] {
        assert_eq!(current.decode(503, bad), Err(Error::Status(503)));
    }
    assert_eq!(
        sessions::end_all(&pin).unwrap().decode(503, committed),
        Err(Error::Status(503))
    );
    assert_eq!(
        sessions::end_others(&pin).unwrap().decode(503, committed),
        Err(Error::Status(503))
    );
    assert_eq!(
        sessions::review(&pin).unwrap().decode(503, committed),
        Err(Error::Status(503))
    );
}
