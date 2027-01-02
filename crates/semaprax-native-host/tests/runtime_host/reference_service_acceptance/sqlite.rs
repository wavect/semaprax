//! Real service processes over one SQLite file.
use super::*;

const NAME: &str = "accept.sqlite";

fn sqlite_workdir(label: &str) -> Workdir {
    let workdir = Workdir::create(label);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            workdir.path("state"),
            std::fs::Permissions::from_mode(0o700),
        )
        .unwrap();
    }
    workdir.write_inputs();
    std::fs::write(
        workdir.path("service.config.json"),
        HOST_CONFIG.replace("snapshot", "sqlite"),
    )
    .unwrap();
    workdir
}

fn refused(workdir: &Workdir, extra: &[&str]) -> String {
    let output = Command::new(SERVER)
        .arg("serve")
        .arg("--project")
        .arg(workdir.example_project())
        .arg("--config")
        .arg(workdir.path("service.config.json"))
        .arg("--state-dir")
        .arg(workdir.path("state"))
        .arg("--outbound-dir")
        .arg(workdir.path("outbound"))
        .arg("--secrets-dir")
        .arg(workdir.path("secrets"))
        .arg("--bundle-dir")
        .arg(workdir.path("bundle"))
        .args(["--port", "9"])
        .args(extra)
        .stdin(Stdio::null())
        .output()
        .expect("run reference server");
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    for directory in ["state", "outbound", "bundle"] {
        assert!(workdir.census(directory).is_empty(), "{directory} touched");
    }
    String::from_utf8(output.stderr).unwrap()
}

#[test]
fn database_authority_outside_the_state_directory_is_refused() {
    let workdir = sqlite_workdir("sqlite-authority");
    for name in ["../accept.sqlite", "/tmp/accept.sqlite"] {
        let stderr = refused(&workdir, &["--sqlite-database", name, "--sqlite-migrate"]);
        assert!(stderr.contains("directly inside --state-dir"), "{stderr}");
        assert!(!stderr.contains("accept.sqlite"), "{stderr}");
    }
    workdir.write_inputs();
    let stderr = refused(&workdir, &["--sqlite-database", NAME, "--sqlite-migrate"]);
    assert!(
        stderr.contains("needs a configuration that selects sqlite"),
        "{stderr}"
    );
}

#[cfg(not(all(
    feature = "system-sqlite",
    any(target_os = "linux", target_os = "macos")
)))]
#[test]
fn a_build_without_the_driver_refuses_sqlite() {
    let workdir = sqlite_workdir("sqlite-no-driver");
    let stderr = refused(&workdir, &["--sqlite-database", NAME, "--sqlite-migrate"]);
    assert!(stderr.contains("no supported SQLite driver"), "{stderr}");
}

#[cfg(all(
    feature = "system-sqlite",
    any(target_os = "linux", target_os = "macos")
))]
mod driver {
    use super::*;

    const CREDENTIALS: &str = r#"{"username":"alice","password":"correct horse 7"}"#;
    const CRASH_BEFORE_COMMIT: &str =
        "SEMAPRAX_REFERENCE_SERVICE_TEST_CRASH_BEFORE_SQLITE_COMMIT_SEQ";

    fn seq(port: u16) -> u64 {
        let (status, body) = http(port, "GET", "/v1/health", "", None);
        assert_eq!(status, 200, "{body}");
        let rest = body.split("\"seq\":").nth(1).unwrap();
        rest.split([',', '}']).next().unwrap().parse().unwrap()
    }

    #[test]
    fn a_missing_database_needs_migration_authority() {
        let workdir = sqlite_workdir("sqlite-missing");
        let stderr = refused(&workdir, &["--sqlite-database", NAME]);
        assert!(stderr.contains("database does not exist"), "{stderr}");
    }

    #[test]
    fn two_processes_lose_no_update_and_recover_from_a_crash() {
        if loopback_denied() {
            eprintln!("skipping: sandbox denies loopback bind");
            return;
        }
        let workdir = sqlite_workdir("sqlite-processes");
        let first = Server::spawn(&workdir, &["--sqlite-database", NAME, "--sqlite-migrate"]);
        let second = Server::spawn(&workdir, &["--sqlite-database", NAME]);
        let (status, body) = http(first.port, "POST", "/v1/register", CREDENTIALS, None);
        assert_eq!(status, 201, "{body}");
        // The second process sees the first one's commit.
        let (status, body) = http(second.port, "POST", "/v1/login", CREDENTIALS, None);
        assert_eq!(status, 200, "{body}");
        let token = field(&body, "token").to_owned();
        let before = seq(first.port);

        let workers: Vec<_> = [first.port, second.port]
            .into_iter()
            .map(|port| {
                let token = token.clone();
                std::thread::spawn(move || {
                    let mut created = 0_u64;
                    for index in 0..10 {
                        let title = format!(r#"{{"title":"{port}-{index}"}}"#);
                        let (status, body) = http(port, "POST", "/v1/tasks", &title, Some(&token));
                        match status {
                            201 => created += 1,
                            409 => assert_eq!(field(&body, "error"), "state_conflict"),
                            503 => assert_eq!(field(&body, "error"), "store_busy"),
                            _ => panic!("unexpected {status}: {body}"),
                        }
                        assert!(!body.contains(NAME), "{body}");
                    }
                    created
                })
            })
            .collect();
        let created: u64 = workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .sum();
        assert!(created > 0);
        // Every acknowledged create, and nothing else, advanced the state.
        assert_eq!(seq(first.port), before + created);
        assert_eq!(seq(second.port), before + created);
        for id in 1..=created {
            let target = format!("/v1/tasks/{id}");
            let (status, body) = http(second.port, "GET", &target, "", Some(&token));
            assert_eq!(status, 200, "{body}");
        }
        drop(first);
        drop(second);

        // Exit after the rows are written but before COMMIT.
        let next = (before + created + 1).to_string();
        let mut crashing = Server::spawn_with_env(
            &workdir,
            &["--sqlite-database", NAME],
            &[(CRASH_BEFORE_COMMIT, next.as_str())],
        );
        let port = crashing.port;
        send_ignoring_response(port, "DELETE", "/v1/tasks/1", "", Some(&token));
        assert_eq!(crashing.wait_for_exit().code(), Some(92));

        let restarted = Server::spawn(&workdir, &["--sqlite-database", NAME]);
        assert_eq!(seq(restarted.port), before + created);
        let (status, body) = http(restarted.port, "GET", "/v1/tasks/1", "", Some(&token));
        assert_eq!(status, 200, "{body}");
        let (status, body) = http(restarted.port, "DELETE", "/v1/tasks/1", "", Some(&token));
        assert_eq!(status, 200, "{body}");
        drop(restarted);

        // The run bundle records intent, never the database or its location.
        for name in workdir.census("bundle") {
            let text = std::fs::read_to_string(workdir.path("bundle").join(name)).unwrap();
            assert!(!text.contains(NAME), "{text}");
        }
    }
}
