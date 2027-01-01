//! Authority, migration and integrity refusals against a real SQLite file.
use super::*;
use crate::reference_service::test_support::TempDir;

const NAME: &str = "service.sqlite";

fn private_fixture(label: &str) -> (TempDir, HeldDirectory) {
    use std::os::unix::fs::PermissionsExt;
    let directory = TempDir::new_canonical(label);
    // Taking a handle pins the mode as well as the directory identity.
    std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let held = platform::hold_directory(directory.path()).unwrap();
    (directory, held)
}

fn open(
    directory: &TempDir,
    held: &HeldDirectory,
    access: SqliteAccess,
) -> Result<SqliteStateStore, SqliteRefusal> {
    SqliteStateStore::open(held, directory.path(), NAME, access)
}

fn refusal(result: Result<SqliteStateStore, SqliteRefusal>) -> SqliteRefusal {
    result.err().expect("database must be refused")
}

#[test]
fn missing_linked_and_mismatched_roots_are_refused() {
    let (directory, held) = private_fixture("sqlite-authority");
    let (outside, _outside_held) = private_fixture("sqlite-outside");

    assert_eq!(
        refusal(open(&directory, &held, SqliteAccess::Existing)),
        SqliteRefusal::Missing
    );
    assert!(
        !directory.path().join(NAME).exists(),
        "refusal creates nothing"
    );

    let target = outside.path().join("other.sqlite");
    std::fs::write(&target, b"").unwrap();
    std::os::unix::fs::symlink(&target, directory.path().join(NAME)).unwrap();
    assert_eq!(
        refusal(open(&directory, &held, SqliteAccess::Migrate)),
        SqliteRefusal::OutsideRoot
    );
    std::fs::remove_file(directory.path().join(NAME)).unwrap();
    std::fs::hard_link(&target, directory.path().join(NAME)).unwrap();
    assert_eq!(
        refusal(open(&directory, &held, SqliteAccess::Migrate)),
        SqliteRefusal::OutsideRoot
    );
    assert!(std::fs::read(&target).unwrap().is_empty());

    // The path must name the directory the operator holds.
    assert_eq!(
        refusal(SqliteStateStore::open(
            &held,
            outside.path(),
            NAME,
            SqliteAccess::Migrate
        )),
        SqliteRefusal::OutsideRoot
    );
}

#[test]
fn migration_is_explicit_private_and_idempotent() {
    let (directory, held) = private_fixture("sqlite-migrate");
    std::fs::write(directory.path().join(NAME), b"").unwrap();
    assert_eq!(
        refusal(open(&directory, &held, SqliteAccess::Existing)),
        SqliteRefusal::MigrationRequired
    );
    std::fs::remove_file(directory.path().join(NAME)).unwrap();

    let store = open(&directory, &held, SqliteAccess::Migrate).unwrap();
    let (state, digest) = store.load_if_changed(None).unwrap().unwrap();
    assert_eq!(state, ServiceState::empty());
    assert!(store.load_if_changed(Some(&digest)).unwrap().is_none());
    let mode = std::fs::metadata(directory.path().join(NAME))
        .unwrap()
        .mode();
    assert_eq!(mode & 0o077, 0, "the database is owner-only");
    drop(store);
    for access in [SqliteAccess::Existing, SqliteAccess::Migrate] {
        let reopened = open(&directory, &held, access).unwrap();
        assert!(reopened.load_if_changed(Some(&digest)).unwrap().is_none());
    }
}

#[test]
fn a_failed_migration_leaves_the_previous_version_usable() {
    let (directory, held) = private_fixture("sqlite-migration-rollback");
    let store = open(&directory, &held, SqliteAccess::Migrate).unwrap();
    let upgrade = [
        Migration {
            version: 1,
            name: MIGRATIONS[0].name,
            statements: MIGRATIONS[0].statements,
        },
        Migration {
            version: 2,
            name: "fails-after-its-first-statement",
            statements: &[
                c"CREATE TABLE partial (id INTEGER PRIMARY KEY)",
                c"INSERT INTO absent_table VALUES (1)",
            ],
        },
    ];
    assert_eq!(
        migrate(&store.connection, &upgrade, SqliteAccess::Existing),
        Err(SqliteRefusal::MigrationRequired)
    );
    assert_eq!(
        migrate(&store.connection, &upgrade, SqliteAccess::Migrate),
        Err(SqliteRefusal::MigrationFailed)
    );
    assert_eq!(applied(&store.connection, MIGRATIONS), Ok(1));
    let partial = store
        .connection
        .query(
            c"SELECT name FROM sqlite_master WHERE name = ?1",
            &[Value::Text("partial")],
            1,
        )
        .unwrap();
    assert!(partial.is_empty(), "DDL rolls back with its migration");
    drop(store);
    open(&directory, &held, SqliteAccess::Existing).unwrap();
}

#[test]
fn foreign_changed_and_corrupt_databases_are_refused() {
    let (directory, held) = private_fixture("sqlite-hostile");
    let path = directory.path().join(NAME);

    std::fs::write(&path, b"").unwrap();
    let foreign = Connection::open(&path, BUSY_MILLISECONDS).unwrap();
    foreign
        .execute(c"CREATE TABLE someone_else (id INTEGER)", &[])
        .unwrap();
    drop(foreign);
    assert_eq!(
        refusal(open(&directory, &held, SqliteAccess::Migrate)),
        SqliteRefusal::ForeignSchema
    );

    // An empty forged migration table must not make unrelated tables ours.
    std::fs::remove_file(&path).unwrap();
    std::fs::write(&path, b"").unwrap();
    let foreign = Connection::open(&path, BUSY_MILLISECONDS).unwrap();
    foreign.execute(c"CREATE TABLE semaprax_migrations (version INTEGER PRIMARY KEY, name TEXT NOT NULL, checksum TEXT NOT NULL)", &[]).unwrap();
    foreign
        .execute(c"CREATE TABLE someone_else (id INTEGER)", &[])
        .unwrap();
    drop(foreign);
    assert_eq!(
        refusal(open(&directory, &held, SqliteAccess::Migrate)),
        SqliteRefusal::ForeignSchema
    );

    std::fs::write(&path, vec![b'x'; 4_096]).unwrap();
    assert_eq!(
        refusal(open(&directory, &held, SqliteAccess::Migrate)),
        SqliteRefusal::Corrupt
    );

    std::fs::remove_file(&path).unwrap();
    let store = open(&directory, &held, SqliteAccess::Migrate).unwrap();
    // A row changed outside the service no longer matches its digest, even
    // when the caller already knows the unchanged stored digest.
    let (_, known) = store.load_if_changed(None).unwrap().unwrap();
    store.execute_for_test(c"INSERT INTO accounts VALUES (1, 'mallory', 'x', 1)");
    assert_eq!(store.load_if_changed(None), Err(SqliteRefusal::Corrupt));
    assert_eq!(
        store.load_if_changed(Some(&known)),
        Err(SqliteRefusal::Corrupt)
    );
    store.execute_for_test(c"CREATE TABLE foreign_table (id INTEGER)");
    drop(store);
    assert_eq!(
        refusal(open(&directory, &held, SqliteAccess::Migrate)),
        SqliteRefusal::ForeignSchema
    );
    let foreign = Connection::open(&path, BUSY_MILLISECONDS).unwrap();
    foreign.execute(c"DROP TABLE foreign_table", &[]).unwrap();
    drop(foreign);
    let store = open(&directory, &held, SqliteAccess::Migrate).unwrap();
    store.execute_for_test(c"UPDATE semaprax_migrations SET checksum = 'edited'");
    drop(store);
    assert_eq!(
        refusal(open(&directory, &held, SqliteAccess::Migrate)),
        SqliteRefusal::MigrationMismatch
    );
}

#[test]
fn hostile_text_is_bound_as_data() {
    let (directory, held) = private_fixture("sqlite-binding");
    let store = open(&directory, &held, SqliteAccess::Migrate).unwrap();
    let (base, base_digest) = store.load_if_changed(None).unwrap().unwrap();
    let mut next = base.clone();
    next.seq = 1;
    next.accounts.push(Account {
        id: 1,
        name: "alice".to_owned(),
        password_phc: "phc".to_owned(),
        created_seq: 1,
    });
    next.tasks.push(Task {
        id: 1,
        owner: 1,
        title: "'); DROP TABLE tasks; -- ?1 \u{e9}".to_owned(),
        status: TaskStatus::Open,
    });
    let next_digest = ServiceState::digest(&next.render());
    assert_eq!(
        store.commit(&base, &base_digest, &next, &next_digest),
        SqliteCommit::Committed
    );
    assert_eq!(
        store.load_if_changed(Some(&base_digest)).unwrap(),
        Some((next.clone(), next_digest.clone()))
    );
    // The same base cannot be replaced twice.
    assert_eq!(
        store.commit(&base, &base_digest, &next, &next_digest),
        SqliteCommit::Conflict
    );
}

#[test]
fn private_root_and_sqlite_sidecars_are_checked() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let (directory, held) = private_fixture("sqlite-sidecars");
    let (outside, _) = private_fixture("sqlite-sidecar-outside");
    let target = outside.path().join("target");
    std::fs::write(&target, b"untouched").unwrap();
    std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    let public = platform::hold_directory(directory.path()).unwrap();
    assert_eq!(
        refusal(SqliteStateStore::open(
            &public,
            directory.path(),
            NAME,
            SqliteAccess::Migrate
        )),
        SqliteRefusal::OutsideRoot
    );
    assert!(!directory.path().join(NAME).exists());
    std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    for suffix in ["-journal", "-wal", "-shm"] {
        let sidecar = directory.path().join(format!("{NAME}{suffix}"));
        symlink(&target, &sidecar).unwrap();
        assert_eq!(
            refusal(open(&directory, &held, SqliteAccess::Migrate)),
            SqliteRefusal::OutsideRoot
        );
        assert!(!directory.path().join(NAME).exists());
        std::fs::remove_file(&sidecar).unwrap();
        std::fs::hard_link(&target, &sidecar).unwrap();
        assert_eq!(
            refusal(open(&directory, &held, SqliteAccess::Migrate)),
            SqliteRefusal::OutsideRoot
        );
        std::fs::remove_file(&sidecar).unwrap();
        std::fs::create_dir(&sidecar).unwrap();
        assert_eq!(
            refusal(open(&directory, &held, SqliteAccess::Migrate)),
            SqliteRefusal::OutsideRoot
        );
        std::fs::remove_dir(&sidecar).unwrap();
    }
    assert_eq!(std::fs::read(&target).unwrap(), b"untouched");
    let store = open(&directory, &held, SqliteAccess::Migrate).unwrap();
    let sidecar = directory.path().join(format!("{NAME}-journal"));
    symlink(&target, &sidecar).unwrap();
    assert_eq!(store.load_if_changed(None), Err(SqliteRefusal::OutsideRoot));
    assert_eq!(std::fs::read(&target).unwrap(), b"untouched");
    std::fs::remove_file(sidecar).unwrap();
    assert!(store.load_if_changed(None).unwrap().is_some());
}
