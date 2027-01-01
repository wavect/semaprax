//! Migrations, validated loads and compare-and-commit writes over one
//! authorized SQLite file.

use std::ffi::CStr;
use std::fs::{Metadata, OpenOptions};
use std::io::ErrorKind;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use semaprax_native_rust_interop_platform::{self as platform, HeldDirectory};

use super::super::json::JsonValue;
use super::super::state::{
    Account, Job, JobState, ServiceState, Session, Task, TaskStatus, WebhookSettlement,
};
use super::connection::{library_is_supported, Cell, Connection, Fault, Value};
use super::{validate_name, SqliteAccess, SqliteCommit, SqliteRefusal};

/// How long one lock acquisition may wait for another connection.
const BUSY_MILLISECONDS: i32 = 2_000;
/// Above every per-table bound in `state`, which makes the exact decision.
const MAX_ROWS: usize = 1_024;

struct Migration {
    version: i64,
    name: &'static str,
    statements: &'static [&'static CStr],
}

impl Migration {
    fn checksum(&self) -> String {
        let mut bytes = Vec::new();
        for statement in self.statements {
            bytes.extend_from_slice(statement.to_bytes());
            bytes.push(0);
        }
        super::super::content_digest(&bytes)
    }
}

/// Applied in order from version 1. Never edit a released entry: append one.
const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "service-state",
    statements: &[
        c"CREATE TABLE service_state (
            singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
            seq INTEGER NOT NULL CHECK (seq >= 0),
            digest TEXT NOT NULL)",
        c"CREATE TABLE accounts (
            id INTEGER PRIMARY KEY CHECK (id > 0),
            name TEXT NOT NULL UNIQUE,
            password_phc TEXT NOT NULL,
            created_seq INTEGER NOT NULL)",
        c"CREATE TABLE sessions (
            ordinal INTEGER PRIMARY KEY,
            id TEXT NOT NULL UNIQUE,
            account INTEGER NOT NULL REFERENCES accounts (id),
            state INTEGER NOT NULL,
            idle_deadline_tick INTEGER NOT NULL,
            absolute_deadline_tick INTEGER NOT NULL)",
        c"CREATE TABLE tasks (
            id INTEGER PRIMARY KEY CHECK (id > 0),
            owner INTEGER NOT NULL REFERENCES accounts (id),
            title TEXT NOT NULL,
            status TEXT NOT NULL)",
        c"CREATE TABLE jobs (
            id INTEGER PRIMARY KEY CHECK (id > 0),
            owner INTEGER NOT NULL REFERENCES accounts (id),
            idempotency_key TEXT NOT NULL UNIQUE,
            description TEXT NOT NULL,
            state TEXT NOT NULL,
            webhook TEXT NOT NULL)",
    ],
}];

impl From<Fault> for SqliteRefusal {
    fn from(fault: Fault) -> Self {
        match fault {
            Fault::Busy => Self::Busy,
            Fault::Corrupt => Self::Corrupt,
            Fault::Failed => Self::Unavailable,
        }
    }
}

/// One open, migrated service database.
pub struct SqliteStateStore {
    connection: Connection,
    root_path: PathBuf,
    root_identity: (u64, u64),
    path: PathBuf,
    file_identity: (u64, u64),
}

impl SqliteStateStore {
    /// Open `name` inside the held `root`. `root_path` must still name that
    /// same directory, because SQLite opens files by path.
    pub fn open(
        root: &HeldDirectory,
        root_path: &Path,
        name: &str,
        access: SqliteAccess,
    ) -> Result<Self, SqliteRefusal> {
        validate_name(name)?;
        if !library_is_supported() {
            return Err(SqliteRefusal::DriverUnavailable);
        }
        // A canonical root has no symbolic links left for NOFOLLOW to refuse.
        let root_path = root_path
            .canonicalize()
            .map_err(|_| SqliteRefusal::Unavailable)?;
        require_same_root(root, &root_path)?;
        let root_identity = private_root(&root_path)?;
        let path = root_path.join(name);
        admit_sidecars(&path)?;
        let before = match admitted_file(&path) {
            Err(SqliteRefusal::Missing) if access == SqliteAccess::Migrate => {
                create_private(&path)?;
                admitted_file(&path)?
            }
            result => result?,
        };
        let connection = Connection::open(&path, BUSY_MILLISECONDS)?;
        // Refuse a file or directory swapped while SQLite was opening it.
        let after = admitted_file(&path)?;
        if (before.dev(), before.ino()) != (after.dev(), after.ino()) {
            return Err(SqliteRefusal::OutsideRoot);
        }
        require_same_root(root, &root_path)?;
        if private_root(&root_path)? != root_identity {
            return Err(SqliteRefusal::OutsideRoot);
        }
        admit_sidecars(&path)?;
        for pragma in [
            c"PRAGMA foreign_keys = ON",
            c"PRAGMA trusted_schema = OFF",
            c"PRAGMA cell_size_check = ON",
            // EXTRA also syncs the directory after the journal is removed.
            c"PRAGMA synchronous = EXTRA",
            // Asks macOS to flush the drive cache; ignored elsewhere.
            c"PRAGMA fullfsync = ON",
        ] {
            connection.execute(pragma, &[])?;
        }
        migrate(&connection, MIGRATIONS, access)?;
        Ok(Self {
            connection,
            root_path,
            root_identity,
            path,
            file_identity: (after.dev(), after.ino()),
        })
    }

    /// Read a consistent, fully validated state, or `None` when the stored
    /// digest already equals `digest`.
    pub fn load_if_changed(
        &self,
        digest: Option<&str>,
    ) -> Result<Option<(ServiceState, String)>, SqliteRefusal> {
        self.check_paths()?;
        self.connection.execute(c"BEGIN", &[])?;
        let loaded = read_state(&self.connection, digest);
        // A read transaction has nothing to keep, whatever the outcome.
        if !rollback(&self.connection) {
            return Err(SqliteRefusal::Unavailable);
        }
        loaded
    }

    /// Replace `base` with `next` in one transaction, only if the database
    /// still holds exactly `base`.
    pub fn commit(
        &self,
        base: &ServiceState,
        base_digest: &str,
        next: &ServiceState,
        next_digest: &str,
    ) -> SqliteCommit {
        // IMMEDIATE takes the writer lock before the comparison, so no other
        // writer can commit between the comparison and the rows.
        if self.check_paths().is_err() {
            return SqliteCommit::RolledBack;
        }
        match self.connection.execute(c"BEGIN IMMEDIATE", &[]) {
            Ok(_) => {}
            Err(Fault::Busy) => return SqliteCommit::Busy,
            Err(_) => return SqliteCommit::RolledBack,
        }
        let failed = match write_state(&self.connection, base, base_digest, next, next_digest) {
            Ok(true) => None,
            Ok(false) => Some(SqliteCommit::Conflict),
            Err(Fault::Busy) => Some(SqliteCommit::Busy),
            Err(_) => Some(SqliteCommit::RolledBack),
        };
        if let Some(outcome) = failed {
            return if rollback(&self.connection) {
                outcome
            } else {
                SqliteCommit::Uncertain
            };
        }
        crash_before_commit_for_acceptance_test(next.seq);
        match self.connection.execute(c"COMMIT", &[]) {
            Ok(_) => SqliteCommit::Committed,
            // A busy COMMIT leaves the transaction open and unpublished.
            Err(Fault::Busy) if !self.connection.is_idle() && rollback(&self.connection) => {
                SqliteCommit::Busy
            }
            Err(_) => {
                rollback(&self.connection);
                SqliteCommit::Uncertain
            }
        }
    }

    fn check_paths(&self) -> Result<(), SqliteRefusal> {
        if private_root(&self.root_path)? != self.root_identity {
            return Err(SqliteRefusal::OutsideRoot);
        }
        let file = admitted_file(&self.path)?;
        if (file.dev(), file.ino()) != self.file_identity {
            return Err(SqliteRefusal::OutsideRoot);
        }
        admit_sidecars(&self.path)
    }

    /// Fault injection for tests, such as a raising trigger or a held lock.
    #[cfg(test)]
    pub(crate) fn execute_for_test(&self, sql: &CStr) {
        self.connection.execute(sql, &[]).expect("test statement");
    }
}

fn require_same_root(root: &HeldDirectory, path: &Path) -> Result<(), SqliteRefusal> {
    if !matches!(platform::directory_is_current_user_private(root), Ok(true)) {
        return Err(SqliteRefusal::OutsideRoot);
    }
    match platform::same_directory_path(root, path) {
        Ok(true) => Ok(()),
        Ok(false) | Err(_) => Err(SqliteRefusal::OutsideRoot),
    }
}

/// Reject directories accessible to other users. This is a mode-bit check,
/// not a defense against ACLs or same-user path replacement.
fn private_root(path: &Path) -> Result<(u64, u64), SqliteRefusal> {
    let metadata = std::fs::symlink_metadata(path).map_err(|_| SqliteRefusal::OutsideRoot)?;
    if !metadata.file_type().is_dir() || metadata.mode() & 0o077 != 0 {
        return Err(SqliteRefusal::OutsideRoot);
    }
    Ok((metadata.dev(), metadata.ino()))
}

/// SQLite owns these names. An existing single-link regular file can be a
/// live sidecar or hot journal; leave its contents to SQLite's recovery.
fn admit_sidecars(path: &Path) -> Result<(), SqliteRefusal> {
    for suffix in ["-journal", "-wal", "-shm"] {
        let mut name = path.as_os_str().to_os_string();
        name.push(suffix);
        match admitted_file(Path::new(&name)) {
            Ok(_) | Err(SqliteRefusal::Missing) => {}
            Err(refusal) => return Err(refusal),
        }
    }
    Ok(())
}

/// Require a regular file with one link. A symbolic or hard link could make a
/// name inside the root refer to a file outside it.
fn admitted_file(path: &Path) -> Result<Metadata, SqliteRefusal> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Err(SqliteRefusal::Missing),
        Err(_) => return Err(SqliteRefusal::Unavailable),
    };
    if !metadata.file_type().is_file() || metadata.nlink() != 1 {
        return Err(SqliteRefusal::OutsideRoot);
    }
    Ok(metadata)
}

/// An empty file is a valid new database. Creating it here, rather than in
/// SQLite, fixes owner-only permissions that the journal then inherits.
fn create_private(path: &Path) -> Result<(), SqliteRefusal> {
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
    {
        Ok(_) => Ok(()),
        // Another instance created it first; the caller checks it again.
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(_) => Err(SqliteRefusal::Unavailable),
    }
}

/// Close any open transaction without publishing it.
fn rollback(connection: &Connection) -> bool {
    if !connection.is_idle() {
        let _ = connection.execute(c"ROLLBACK", &[]);
    }
    connection.is_idle()
}

/// Verify the applied history and return how many migrations it covers.
fn applied(connection: &Connection, migrations: &[Migration]) -> Result<usize, SqliteRefusal> {
    let tables = connection.query(
        c"SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name",
        &[],
        MAX_ROWS,
    )?;
    let mut has_history = false;
    for row in &tables {
        has_history |= row[0].text()? == "semaprax_migrations";
    }
    if !has_history {
        return if tables.is_empty() {
            Ok(0)
        } else {
            Err(SqliteRefusal::ForeignSchema)
        };
    }
    let rows = connection.query(
        c"SELECT version, name, checksum FROM semaprax_migrations ORDER BY version",
        &[],
        MAX_ROWS,
    )?;
    if rows.is_empty() && tables.len() != 1 {
        // An empty history does not authorize adopting somebody else's tables.
        return Err(SqliteRefusal::ForeignSchema);
    }
    if rows.len() > migrations.len() {
        return Err(SqliteRefusal::MigrationMismatch);
    }
    // Version 1 has a closed table inventory. A valid history does not
    // authorize adopting an unrelated table added to the same file.
    if migrations.len() == 1 && rows.len() == 1 {
        let expected = [
            "accounts",
            "jobs",
            "semaprax_migrations",
            "service_state",
            "sessions",
            "tasks",
        ];
        if tables.len() != expected.len()
            || tables
                .iter()
                .zip(expected)
                .any(|(row, name)| row[0].text() != Ok(name))
        {
            return Err(SqliteRefusal::ForeignSchema);
        }
    }
    for (row, migration) in rows.iter().zip(migrations) {
        if row[0].int()? != migration.version
            || row[1].text()? != migration.name
            || row[2].text()? != migration.checksum()
        {
            return Err(SqliteRefusal::MigrationMismatch);
        }
    }
    Ok(rows.len())
}

/// Apply every pending migration in one transaction.
fn migrate(
    connection: &Connection,
    migrations: &[Migration],
    access: SqliteAccess,
) -> Result<(), SqliteRefusal> {
    if applied(connection, migrations)? == migrations.len() {
        return Ok(());
    }
    if access != SqliteAccess::Migrate {
        return Err(SqliteRefusal::MigrationRequired);
    }
    connection.execute(c"BEGIN IMMEDIATE", &[])?;
    let outcome = apply_pending(connection, migrations).and_then(|()| {
        connection
            .execute(c"COMMIT", &[])
            .map(|_| ())
            .map_err(migration_fault)
    });
    if outcome.is_err() && !rollback(connection) {
        return Err(SqliteRefusal::Unavailable);
    }
    outcome
}

fn migration_fault(fault: Fault) -> SqliteRefusal {
    match fault {
        Fault::Failed => SqliteRefusal::MigrationFailed,
        other => other.into(),
    }
}

fn apply_pending(connection: &Connection, migrations: &[Migration]) -> Result<(), SqliteRefusal> {
    // Read the history again under the writer lock: another instance may have
    // migrated while this one waited.
    let done = applied(connection, migrations)?;
    if done == 0 {
        connection
            .execute(
                c"CREATE TABLE IF NOT EXISTS semaprax_migrations (
                    version INTEGER PRIMARY KEY CHECK (version > 0),
                    name TEXT NOT NULL,
                    checksum TEXT NOT NULL)",
                &[],
            )
            .map_err(migration_fault)?;
    }
    for migration in &migrations[done..] {
        for statement in migration.statements {
            connection
                .execute(statement, &[])
                .map_err(migration_fault)?;
        }
        connection
            .execute(
                c"INSERT INTO semaprax_migrations (version, name, checksum) VALUES (?1, ?2, ?3)",
                &[
                    Value::Int(migration.version),
                    Value::Text(migration.name),
                    Value::Text(&migration.checksum()),
                ],
            )
            .map_err(migration_fault)?;
    }
    if done == 0 {
        let genesis = ServiceState::digest(&ServiceState::empty().render());
        connection
            .execute(
                c"INSERT INTO service_state (singleton, seq, digest) VALUES (1, 0, ?1)",
                &[Value::Text(&genesis)],
            )
            .map_err(migration_fault)?;
    }
    Ok(())
}

fn read_state(
    connection: &Connection,
    known: Option<&str>,
) -> Result<Option<(ServiceState, String)>, SqliteRefusal> {
    let head = connection.query(
        c"SELECT seq, digest FROM service_state WHERE singleton = 1",
        &[],
        1,
    )?;
    let head = head.first().ok_or(SqliteRefusal::Corrupt)?;
    let digest = head[1].text()?.to_owned();
    let state = ServiceState {
        seq: head[0].int()?,
        accounts: rows(
            connection,
            c"SELECT id, name, password_phc, created_seq FROM accounts ORDER BY id",
            |row| {
                Ok(Account {
                    id: row[0].int()?,
                    name: row[1].text()?.to_owned(),
                    password_phc: row[2].text()?.to_owned(),
                    created_seq: row[3].int()?,
                })
            },
        )?,
        sessions: rows(
            connection,
            c"SELECT id, account, state, idle_deadline_tick, absolute_deadline_tick
              FROM sessions ORDER BY ordinal",
            |row| {
                Ok(Session {
                    id: row[0].text()?.to_owned(),
                    account: row[1].int()?,
                    state: u8::try_from(row[2].int()?).map_err(|_| Fault::Corrupt)?,
                    idle_deadline_tick: row[3].int()?,
                    absolute_deadline_tick: row[4].int()?,
                })
            },
        )?,
        tasks: rows(
            connection,
            c"SELECT id, owner, title, status FROM tasks ORDER BY id",
            |row| {
                Ok(Task {
                    id: row[0].int()?,
                    owner: row[1].int()?,
                    title: row[2].text()?.to_owned(),
                    status: TaskStatus::decode(row[3].text()?).ok_or(Fault::Corrupt)?,
                })
            },
        )?,
        jobs: rows(
            connection,
            c"SELECT id, owner, idempotency_key, description, state, webhook FROM jobs ORDER BY id",
            |row| {
                Ok(Job {
                    id: row[0].int()?,
                    owner: row[1].int()?,
                    key: row[2].text()?.to_owned(),
                    desc: row[3].text()?.to_owned(),
                    state: JobState::decode(row[4].text()?).ok_or(Fault::Corrupt)?,
                    webhook: WebhookSettlement::decode(&JsonValue::Str(row[5].text()?.to_owned()))
                        .map_err(|_| Fault::Corrupt)?,
                })
            },
        )?,
    };
    // The snapshot decoder owns every bound and reference rule, and the
    // stored digest binds the rows to the transaction that wrote them.
    let rendered = state.render();
    if ServiceState::digest(&rendered) != digest
        || ServiceState::decode(rendered.as_bytes()).as_ref() != Ok(&state)
    {
        return Err(SqliteRefusal::Corrupt);
    }
    if known == Some(digest.as_str()) {
        Ok(None)
    } else {
        Ok(Some((state, digest)))
    }
}

fn rows<T>(
    connection: &Connection,
    sql: &CStr,
    decode: impl Fn(&[Cell]) -> Result<T, Fault>,
) -> Result<Vec<T>, Fault> {
    connection
        .query(sql, &[], MAX_ROWS)?
        .iter()
        .map(|row| decode(row))
        .collect()
}

/// Write only the rows that differ. Returns `false`, having written nothing,
/// when the database no longer holds `base`.
fn write_state(
    connection: &Connection,
    base: &ServiceState,
    base_digest: &str,
    next: &ServiceState,
    next_digest: &str,
) -> Result<bool, Fault> {
    let claimed = connection.execute(
        c"UPDATE service_state SET seq = ?1, digest = ?2
          WHERE singleton = 1 AND seq = ?3 AND digest = ?4",
        &[
            Value::Int(next.seq),
            Value::Text(next_digest),
            Value::Int(base.seq),
            Value::Text(base_digest),
        ],
    )?;
    if claimed != 1 {
        return Ok(false);
    }
    // Delete referencing rows before accounts, and insert accounts first.
    for job in &base.jobs {
        if next.job_by_id(job.id).is_none() {
            connection.execute(c"DELETE FROM jobs WHERE id = ?1", &[Value::Int(job.id)])?;
        }
    }
    for task in &base.tasks {
        if next.task_by_id(task.id).is_none() {
            connection.execute(c"DELETE FROM tasks WHERE id = ?1", &[Value::Int(task.id)])?;
        }
    }
    for session in &base.sessions {
        if next.session_by_id(&session.id).is_none() {
            connection.execute(
                c"DELETE FROM sessions WHERE id = ?1",
                &[Value::Text(&session.id)],
            )?;
        }
    }
    for account in &base.accounts {
        if next.account_by_id(account.id).is_none() {
            connection.execute(
                c"DELETE FROM accounts WHERE id = ?1",
                &[Value::Int(account.id)],
            )?;
        }
    }
    for account in &next.accounts {
        if base.account_by_id(account.id) != Some(account) {
            connection.execute(
                c"INSERT INTO accounts (id, name, password_phc, created_seq)
                  VALUES (?1, ?2, ?3, ?4)
                  ON CONFLICT (id) DO UPDATE SET name = excluded.name,
                    password_phc = excluded.password_phc, created_seq = excluded.created_seq",
                &[
                    Value::Int(account.id),
                    Value::Text(&account.name),
                    Value::Text(&account.password_phc),
                    Value::Int(account.created_seq),
                ],
            )?;
        }
    }
    for session in &next.sessions {
        if base.session_by_id(&session.id) != Some(session) {
            connection.execute(
                c"INSERT INTO sessions
                    (id, account, state, idle_deadline_tick, absolute_deadline_tick)
                  VALUES (?1, ?2, ?3, ?4, ?5)
                  ON CONFLICT (id) DO UPDATE SET account = excluded.account,
                    state = excluded.state, idle_deadline_tick = excluded.idle_deadline_tick,
                    absolute_deadline_tick = excluded.absolute_deadline_tick",
                &[
                    Value::Text(&session.id),
                    Value::Int(session.account),
                    Value::Int(i64::from(session.state)),
                    Value::Int(session.idle_deadline_tick),
                    Value::Int(session.absolute_deadline_tick),
                ],
            )?;
        }
    }
    for task in &next.tasks {
        if base.task_by_id(task.id) != Some(task) {
            connection.execute(
                c"INSERT INTO tasks (id, owner, title, status) VALUES (?1, ?2, ?3, ?4)
                  ON CONFLICT (id) DO UPDATE SET owner = excluded.owner,
                    title = excluded.title, status = excluded.status",
                &[
                    Value::Int(task.id),
                    Value::Int(task.owner),
                    Value::Text(&task.title),
                    Value::Text(task.status.encode()),
                ],
            )?;
        }
    }
    for job in &next.jobs {
        if base.job_by_id(job.id) != Some(job) {
            connection.execute(
                c"INSERT INTO jobs (id, owner, idempotency_key, description, state, webhook)
                  VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                  ON CONFLICT (id) DO UPDATE SET owner = excluded.owner,
                    idempotency_key = excluded.idempotency_key,
                    description = excluded.description, state = excluded.state,
                    webhook = excluded.webhook",
                &[
                    Value::Int(job.id),
                    Value::Int(job.owner),
                    Value::Text(&job.key),
                    Value::Text(&job.desc),
                    Value::Text(job.state.encode()),
                    Value::Text(&job.webhook.encode()),
                ],
            )?;
        }
    }
    Ok(true)
}

/// Debug-only process crash between the row writes and `COMMIT`, in the same
/// style as the existing completion crash hook in `mapping`. It can only stop
/// the process; it grants nothing and is absent from release builds.
#[cfg(debug_assertions)]
fn crash_before_commit_for_acceptance_test(next_seq: i64) {
    const VAR: &str = "SEMAPRAX_REFERENCE_SERVICE_TEST_CRASH_BEFORE_SQLITE_COMMIT_SEQ";
    if std::env::var(VAR).is_ok_and(|value| value.parse::<i64>() == Ok(next_seq)) {
        std::process::exit(92);
    }
}

#[cfg(not(debug_assertions))]
fn crash_before_commit_for_acceptance_test(_next_seq: i64) {}

#[cfg(test)]
#[path = "driver_tests.rs"]
mod tests;
