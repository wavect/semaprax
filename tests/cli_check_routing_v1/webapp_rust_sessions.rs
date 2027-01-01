use super::*;

const BOARD: &[u8] = include_bytes!("../../examples/webapp/workboard.spx");

#[test]
fn webapp_rust_sessions_are_opt_in_and_follow_the_selected_access_mode() {
    let root = fixture();
    fs::write(root.join("app.spx"), BOARD).unwrap();
    for mode in ["--rust-client", "--rust-api"] {
        let project = |options: &[&str]| {
            let args = ["app.spx", mode];
            let out = stable(
                &root,
                &[&args[..], options].concat(),
                &[options, &args].concat(),
            );
            unchanged(&root, BOARD);
            out
        };
        let plain = project(&[]);
        assert!(!plain.contains("/api/session/all"));
        for marker in [
            "with_session",
            "change_password",
            "/api/session/password",
            "PasswordChanged",
            "end_others",
            "/api/session/others",
            "OtherSessionsEnded",
            "--self-service-password",
            "end_current",
            "CurrentSessionEnded",
            "remaining_at_check",
            "X-Semaprax-Session-Remaining-Ms",
            "Binding::from_headers",
            "sign_in(",
            "discover_with",
            "for_account(",
        ] {
            assert!(
                !plain.contains(marker),
                "{mode} exposed {marker} without --sessions"
            );
        }
        assert!(!plain.contains("pub mod sessions") && !plain.contains("client::sessions::"));
        for (options, writer) in [
            (&["--sessions"][..], true),
            (&["--sessions", "--entity", "task", "--read-only"], false),
        ] {
            let out = project(options);
            for marker in [
                "change_password",
                "/api/session/password",
                "PasswordChanged",
                "end_others",
                "/api/session/others",
                "OtherSessionsEnded",
                "end_current",
                "CurrentSessionEnded",
                "sign_in(",
                "prepare_create()",
                "csrf()",
                "CsrfToken",
            ] {
                assert_eq!(out.contains(marker), writer, "{mode} {options:?} {marker}");
            }
            assert!(out.contains("with_session") && out.contains("Error::InvalidSession"));
            assert!(out.contains("X-Semaprax-Session-Remaining-Ms"));
            assert!(out.contains("remaining_at_check"));
            assert!(out.contains("discover_with") && out.contains("discover_with_async"));
            assert!(out.contains("for_account("));
            if mode == "--rust-client" {
                let (_, client) = out.split_once("pub mod client {").unwrap();
                let (client, _) = client.split_once("pub mod enums {").unwrap();
                let (_, sessions) = client.split_once("pub mod sessions {").unwrap();
                assert!(sessions.contains("pub fn review(pin: &str)"));
                assert!(sessions.contains("pub struct Binding"));
                assert!(sessions.contains("pub struct Discovery"));
                assert!(sessions.contains(r#"#[serde(rename = "email")]"#));
                assert_eq!(sessions.contains("pub fn sign_in("), writer);
                assert!(sessions.contains("pub fn from_headers<'a>("));
                assert!(sessions.contains("pub fn pin("));
                assert!(sessions.contains("pub fn remaining_at_check("));
                assert!(sessions.contains("pub fn bind"));
                assert_eq!(sessions.contains("pub fn end_current(pin: &str)"), writer);
                assert_eq!(sessions.contains("pub fn end_all(pin: &str)"), writer);
                assert_eq!(sessions.contains("pub fn end_others(pin: &str)"), writer);
                if writer {
                    let compact = sessions
                        .split_whitespace()
                        .collect::<String>()
                        .replace(",)", ")");
                    assert!(compact.contains("pubfnchange_password(pin:&str,current_password:&str,new_password:&str)->Result<Request<()>>"));
                    assert!(out.contains("Error::PasswordChanged"));
                } else {
                    assert!(!out.contains("end_all"));
                    assert!(out.contains("pub mod task {"));
                    assert!(!out.contains("pub mod member {"));
                }
            } else {
                assert!(out.contains("client::sessions::review"));
                assert!(out.contains("client::sessions::Binding::from_headers(status, headers)"));
                assert!(out.contains("Binding::pin()"));
                assert!(out.contains("remaining_at_check() -> std::time::Duration"));
                assert!(out.contains("Binding::bind(out, elapsed)"));
                assert_eq!(
                    out.contains("client::sessions::end_current(pin:&str)? -> ()"),
                    writer
                );
                assert_eq!(out.contains("client::sessions::end_all"), writer);
                assert_eq!(out.contains("client::sessions::end_others"), writer);
                assert_eq!(out.contains("--self-service-password"), writer);
                if writer {
                    assert!(out.contains("client::sessions::change_password(pin:&str, current_password:&str, new_password:&str)? -> ()"));
                    assert!(out.contains("exact committed 503"));
                    assert!(out.contains("Error::PasswordChanged"));
                    assert!(out.contains(
                        "DELETE /api/session ends this session only. The exact committed 503"
                    ));
                    assert!(out.contains("Error::CurrentSessionEnded"));
                } else {
                    assert!(out.contains("mod task [read-only]"));
                    assert!(!out.contains("mod member ["));
                }
            }
        }
        if mode == "--rust-client" {
            let pinned = project(&["--sessions", "--pin-projection", "--title", "Desk"]);
            assert!(pinned.contains("X-Semaprax-Projection"));
            assert!(pinned.contains("pub fn end_all(pin: &str)"));
            assert!(pinned.contains("pub fn change_password("));
        }
        assert_eq!(project(&[]), plain);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn webapp_rust_sessions_keep_custom_login_name_without_account_module() {
    let root = fixture();
    let app = std::str::from_utf8(BOARD)
        .unwrap()
        .replace("email", "handle");
    fs::write(root.join("app.spx"), &app).unwrap();
    let out = stable(
        &root,
        &["app.spx", "--rust-client", "--sessions", "--entity", "task"],
        &["--entity", "task", "--sessions", "app.spx", "--rust-client"],
    );
    assert!(out.contains(r#"#[serde(rename = "handle")]"#));
    assert!(!out.contains("pub mod member {"));
    unchanged(&root, app.as_bytes());
}

#[test]
fn webapp_rust_writers_prepare_csrf_without_accounts() {
    let source = include_bytes!("../../examples/webapp/repairs.spx");
    let root = fixture();
    fs::write(root.join("app.spx"), source).unwrap();
    for mode in ["--rust-api", "--rust-client"] {
        let out = stable(
            &root,
            &["app.spx", mode, "--entity", "repair"],
            &["--entity", "repair", mode, "app.spx"],
        );
        assert!(out.contains("prepare_create()") && out.contains("csrf()"));
        let status = if mode == "--rust-api" {
            "ticket.status()"
        } else {
            "pub fn status(&self) -> client::Guarded<bool>"
        };
        assert!(out.contains(status));
        assert!(!out.contains("sign_in("));
        let reader = stable(
            &root,
            &["app.spx", mode, "--read-only"],
            &["--read-only", mode, "app.spx"],
        );
        assert!(!reader.contains("prepare_create") && !reader.contains("CsrfToken"));
        assert!(!reader.contains(status));
        unchanged(&root, source);
    }
}

#[test]
fn webapp_rust_sessions_require_an_account_even_with_a_selected_entity() {
    let root = fixture();
    let source = include_bytes!("../../examples/webapp/tickets.spx");
    fs::write(root.join("app.spx"), source).unwrap();
    for mode in ["--rust-client", "--rust-api"] {
        let args = ["app.spx", mode, "--sessions", "--entity", "ticket"];
        let out = webapp(&root, &args);
        assert_eq!(out.status.code(), Some(1), "{args:?} {out:?}");
        assert!(out.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("SPX-WA108"),
            "{out:?}"
        );
        unchanged(&root, source);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn webapp_rust_sessions_reject_mixed_modes_and_missing_operands_without_writes() {
    let root = fixture();
    fs::write(root.join("app.spx"), BOARD).unwrap();
    for args in [
        &["--rust-client", "--sessions"][..],
        &["app.spx", "--sessions"],
        &["app.spx", "--sessions", "--read-only"],
        &["app.spx", "--sessions", "--api"],
        &["app.spx", "--api", "--json", "--sessions"],
        &["app.spx", "--sessions", "--graph"],
        &["app.spx", "--verify-site", "site", "--sessions"],
        &["--new", "board", "--sessions"],
        &["app.spx", "--rust-api", "--pin-projection", "--sessions"],
        &["app.spx", "--rust-client", "--sessions", "--sessions"],
        &["app.spx", "--rust-client", "--sessions", "--title", "Desk"],
        &["app.spx", "--rust-client", "--sessions", "-o", "site"],
        &["app.spx", "--rust-api", "--sessions", "--output", "site"],
        &["app.spx", "--rust-client", "--entity", "--sessions"],
        &["app.spx", "--verify-site", "--sessions"],
        &["app.spx", "--title", "--sessions"],
        &["app.spx", "-o", "--sessions"],
    ] {
        let out = webapp(&root, args);
        assert_eq!(out.status.code(), Some(2), "{args:?} {out:?}");
        assert!(out.stdout.is_empty() && !out.stderr.is_empty());
        unchanged(&root, BOARD);
    }
    fs::remove_dir_all(root).unwrap();
}
