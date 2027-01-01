//! One generated service over a real SQLite file: create, conflicting update,
//! injected failure, contention and restart.
use super::*;
use crate::reference_service::sqlite_store::SqliteAccess;
use semaprax::project::{derive_project_scaffold_v1_with_layout, ProjectRevision, ScaffoldLayout};
use std::sync::Arc;

const NAME: &str = "service.sqlite";
const CREDENTIALS: &str = r#"{"username":"alice","password":"correct horse 7"}"#;

struct Deployment {
    state: TempDir,
    outbound: TempDir,
    secrets: TempDir,
    _project: TempDir,
    revision: &'static ProjectRevision,
}

struct Instance {
    host: BoundHost<'static, 'static>,
    committed: CommittedState,
}

impl Instance {
    fn send(&mut self, exchange: &HttpExchange) -> PendingResponse {
        handle(&mut self.host, &mut self.committed, exchange)
    }

    fn database(&self) -> &SqliteStateStore {
        self.host.database.as_ref().unwrap()
    }
}

fn held(directory: &TempDir) -> &'static HeldDirectory {
    Box::leak(Box::new(
        platform::hold_directory(directory.path()).unwrap(),
    ))
}

fn sqlite_intent() -> ServiceHostAdapterRequestV1 {
    let snapshot = decode_host_intent("https://127.0.0.1:9", "semaprax-json-events");
    let text = std::str::from_utf8(snapshot.canonical_bytes())
        .unwrap()
        .replace(r#""adapter":"snapshot""#, r#""adapter":"sqlite""#)
        .replace(
            r#""capabilities":["#,
            r#""capabilities":["semaprax.service.database.sqlite.v1","#,
        );
    semaprax::project::service_host_adapter_request::decode(text.as_bytes()).unwrap()
}

impl Deployment {
    fn create() -> Self {
        let (project, _held) = TempDir::hold("sqlite-service-project");
        let scaffold = derive_project_scaffold_v1_with_layout(
            "sqlite-service",
            "service",
            ScaffoldLayout::Tables,
        )
        .unwrap();
        for file in scaffold.files() {
            let path = project.path().join(file.path());
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, file.bytes()).unwrap();
        }
        let revision: &'static Arc<ProjectRevision> = Box::leak(Box::new(
            with_authenticated_project(&project.path().join("semaprax.toml"), |snapshot| {
                snapshot.check()?;
                Ok(snapshot.retain_revision())
            })
            .unwrap(),
        ));
        let (state, _held) = TempDir::hold("sqlite-service-state");
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(state.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let (outbound, _held) = TempDir::hold("sqlite-service-outbound");
        let (secrets, secrets_held) = TempDir::hold("sqlite-service-secrets");
        write_secret(&secrets_held, "auth.pepper", &[1_u8; 32]);
        write_secret(&secrets_held, "auth.session", &[2_u8; 32]);
        write_secret(&secrets_held, "webhook.signing", &[3_u8; 32]);
        Self {
            state,
            outbound,
            secrets,
            _project: project,
            revision,
        }
    }

    fn grants(&self) -> HostGrants<'static> {
        let intent = sqlite_intent();
        let secrets = crate::reference_service::secrets::resolve(
            held(&self.secrets),
            intent.secrets().unwrap(),
        )
        .unwrap();
        HostGrants::from_trusted_host(
            held(&self.state),
            held(&self.outbound),
            secrets,
            None,
            DEPLOYMENT.to_owned(),
            OutboundCheckpointSyncMode::FileOnly,
            DEFAULT_SESSION_IDLE_SECONDS,
            DEFAULT_SESSION_ABSOLUTE_SECONDS,
        )
        .unwrap()
    }

    fn database(&self, access: SqliteAccess) -> SqliteStateStore {
        SqliteStateStore::open(held(&self.state), self.state.path(), NAME, access).unwrap()
    }

    fn bind(
        &self,
        intent: &ServiceHostAdapterRequestV1,
        grants: HostGrants<'static>,
        initial: InitialState,
    ) -> Result<Instance, BindRefusal> {
        let decisions = DecisionEngine::bind(
            self.revision,
            crate::reference_service::decisions::DECISION_MAX_STEPS,
        )
        .unwrap();
        bind(intent, decisions, grants, initial)
            .map(|(host, committed)| Instance { host, committed })
    }

    fn start(&self, access: SqliteAccess, initial: InitialState) -> Result<Instance, BindRefusal> {
        let grants = self.grants().with_database(self.database(access));
        self.bind(&sqlite_intent(), grants, initial)
    }
}

fn expect_error(response: &PendingResponse, status: u16, code: &str) {
    assert_eq!(response.status, status, "{}", response.body);
    assert_eq!(field(&response.body, "error").as_str(), Some(code));
}

fn login_and_create(instance: &mut Instance) -> String {
    let registered = instance.send(&exchange("POST", "/v1/register", CREDENTIALS, None));
    assert_eq!(registered.status, 201, "{}", registered.body);
    let login = instance.send(&exchange("POST", "/v1/login", CREDENTIALS, None));
    assert_eq!(login.status, 200, "{}", login.body);
    let token = field(&login.body, "token").as_str().unwrap().to_owned();
    let created = instance.send(&exchange(
        "POST",
        "/v1/tasks",
        r#"{"title":"write the report"}"#,
        Some(&token),
    ));
    assert_eq!(created.status, 201, "{}", created.body);
    token
}

fn task_status(instance: &mut Instance, token: &str) -> String {
    let fetched = instance.send(&exchange("GET", "/v1/tasks/1", "", Some(token)));
    assert_eq!(fetched.status, 200, "{}", fetched.body);
    field(&fetched.body, "status").as_str().unwrap().to_owned()
}

#[test]
fn generated_service_survives_conflict_injected_failure_and_restart() {
    let deployment = Deployment::create();
    let mut first = deployment
        .start(SqliteAccess::Migrate, InitialState::Genesis)
        .unwrap();
    let token = login_and_create(&mut first);
    let mut second = deployment
        .start(SqliteAccess::Existing, InitialState::Genesis)
        .unwrap();
    assert_eq!(task_status(&mut second, &token), "open");

    // The clock runs after the first instance read its state and before it
    // commits, so the second instance's write lands exactly in between.
    let done = exchange("PATCH", "/v1/tasks/1", r#"{"status":"done"}"#, Some(&token));
    let reopen = exchange("PATCH", "/v1/tasks/1", r#"{"status":"open"}"#, Some(&token));
    let seq = first.committed.state.seq;
    let refused = handle_with_clock(&mut first.host, &mut first.committed, &reopen, &mut || {
        let winner = second.send(&done);
        assert_eq!(winner.status, 200, "{}", winner.body);
        current_tick()
    });
    expect_error(&refused, 409, "state_conflict");
    assert_eq!(
        field(&refused.body, "state").as_str(),
        Some(second.committed.digest())
    );
    assert_eq!(first.committed.state.seq, seq + 1, "only the winner counts");
    assert_eq!(task_status(&mut first, &token), "done");

    // The trigger raises after the sequence row was already updated inside
    // the same transaction, so this also checks that the earlier write rolls back.
    first.database().execute_for_test(
        c"CREATE TRIGGER injected AFTER UPDATE ON tasks BEGIN SELECT RAISE(ABORT, 'injected'); END",
    );
    let before = first.committed.digest.clone();
    let failed = first.send(&reopen);
    expect_error(&failed, 503, "store_unavailable");
    assert!(!failed.body.contains("injected"), "{}", failed.body);
    assert_eq!(first.committed.digest, before);
    assert_eq!(task_status(&mut second, &token), "done");
    assert_eq!(second.committed.digest, before);
    first.database().execute_for_test(c"DROP TRIGGER injected");
    let retried = first.send(&reopen);
    assert_eq!(retried.status, 200, "{}", retried.body);

    let digest = first.committed.digest.clone();
    drop(first);
    drop(second);
    assert_eq!(
        deployment
            .start(SqliteAccess::Existing, InitialState::Digest(before))
            .err(),
        Some(BindRefusal::UnknownState),
        "a stale operator pin is refused"
    );
    let mut restarted = deployment
        .start(SqliteAccess::Existing, InitialState::Digest(digest.clone()))
        .unwrap();
    assert_eq!(restarted.committed.digest, digest);
    assert_eq!(task_status(&mut restarted, &token), "open");
    // The database replaces the snapshot files; it does not shadow them.
    let names: Vec<_> = inventory(deployment.state.path())
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, [PathBuf::from(NAME)]);
}

#[test]
fn a_held_writer_lock_is_a_bounded_refusal() {
    let deployment = Deployment::create();
    let mut service = deployment
        .start(SqliteAccess::Migrate, InitialState::Genesis)
        .unwrap();
    let token = login_and_create(&mut service);
    let other = deployment.database(SqliteAccess::Existing);
    let digest = service.committed.digest.clone();
    let create = exchange("POST", "/v1/tasks", r#"{"title":"waits"}"#, Some(&token));

    other.execute_for_test(c"BEGIN IMMEDIATE");
    expect_error(&service.send(&create), 503, "store_busy");
    assert_eq!(service.committed.digest, digest);
    assert_eq!(task_status(&mut service, &token), "open", "reads continue");
    other.execute_for_test(c"ROLLBACK");
    assert_eq!(service.send(&create).status, 201);
}

#[test]
fn a_settled_completion_is_kept_when_another_write_wins() {
    let deployment = Deployment::create();
    let mut first = deployment
        .start(SqliteAccess::Migrate, InitialState::Genesis)
        .unwrap();
    let token = login_and_create(&mut first);
    let job = r#"{"key":"job-1","desc":"task-1"}"#;
    let enqueued = first.send(&exchange("POST", "/v1/jobs/enqueue", job, Some(&token)));
    assert_eq!(enqueued.status, 200, "{}", enqueued.body);
    let mut second = deployment
        .start(SqliteAccess::Existing, InitialState::Genesis)
        .unwrap();

    let create = exchange("POST", "/v1/tasks", r#"{"title":"wins"}"#, Some(&token));
    let complete = exchange("POST", "/v1/jobs/1/complete", "", Some(&token));
    let completed = handle_with_clock(
        &mut first.host,
        &mut first.committed,
        &complete,
        &mut || {
            assert_eq!(second.send(&create).status, 201);
            current_tick()
        },
    );
    assert_eq!(completed.status, 200, "{}", completed.body);
    assert!(
        first.committed.state.task_by_id(2).is_some(),
        "the winning write is preserved"
    );
    let replay = second.send(&complete);
    expect_error(&replay, 409, "already_completed");
}

#[test]
fn intent_and_grant_must_agree() {
    let deployment = Deployment::create();
    assert_eq!(
        deployment
            .bind(&sqlite_intent(), deployment.grants(), InitialState::Genesis)
            .err(),
        Some(BindRefusal::MissingDatabaseGrant)
    );
    let snapshot = decode_host_intent("https://127.0.0.1:9", "semaprax-json-events");
    let grants = deployment
        .grants()
        .with_database(deployment.database(SqliteAccess::Migrate));
    assert_eq!(
        deployment
            .bind(&snapshot, grants, InitialState::Genesis)
            .err(),
        Some(BindRefusal::UnexpectedDatabaseGrant)
    );
}
