//! Explicitly authorized SQLite state for the reference service.
//!
//! Configuration can ask for `sqlite`, but only the operator can name a
//! database. The name is one file inside the held state directory, so a
//! configuration, request or environment value never selects a path.
//!
//! The driver links the operating system's `sqlite3` library and is compiled
//! only with the `system-sqlite` feature on Linux and macOS. Other builds
//! keep this interface and refuse with [`SqliteRefusal::DriverUnavailable`].
//!
//! SQLite serializes writers that share one local file. It is not distributed
//! write coordination: there is no replication, lease, or consensus here.

#[cfg(all(
    feature = "system-sqlite",
    any(target_os = "linux", target_os = "macos")
))]
mod connection;
#[cfg(all(
    feature = "system-sqlite",
    any(target_os = "linux", target_os = "macos")
))]
mod driver;
#[cfg(all(
    feature = "system-sqlite",
    any(target_os = "linux", target_os = "macos")
))]
pub use driver::SqliteStateStore;

#[cfg(not(all(
    feature = "system-sqlite",
    any(target_os = "linux", target_os = "macos")
)))]
mod unavailable;
#[cfg(not(all(
    feature = "system-sqlite",
    any(target_os = "linux", target_os = "macos")
)))]
pub use unavailable::SqliteStateStore;

/// Whether this build carries the SQLite driver.
pub const DRIVER_AVAILABLE: bool = cfg!(all(
    feature = "system-sqlite",
    any(target_os = "linux", target_os = "macos")
));

const MAX_NAME_BYTES: usize = 64;
const NAME_SUFFIX: &str = ".sqlite";

/// What the operator allows when opening the database.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SqliteAccess {
    /// Use a current database. A missing or outdated one is refused.
    Existing,
    /// Also create a missing database and apply pending migrations.
    Migrate,
}

/// Stable reasons for refusing to open or read a database.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SqliteRefusal {
    DriverUnavailable,
    /// The name is not a short portable `*.sqlite` file name.
    InvalidName,
    /// The name or file reaches outside the held state directory.
    OutsideRoot,
    Missing,
    MigrationRequired,
    /// The applied history differs from this build's migrations.
    MigrationMismatch,
    /// The file already holds tables that this service did not create.
    ForeignSchema,
    MigrationFailed,
    Busy,
    Corrupt,
    Unavailable,
}

impl SqliteRefusal {
    /// Operator-facing text. It names neither the path nor stored data.
    pub const fn message(self) -> &'static str {
        match self {
            Self::DriverUnavailable => "this build or system has no supported SQLite driver",
            Self::InvalidName => "database name must be a short portable *.sqlite file name",
            Self::OutsideRoot => "database must be a regular file directly inside --state-dir",
            Self::Missing => "database does not exist; --sqlite-migrate authorizes creating it",
            Self::MigrationRequired => {
                "database has pending migrations; --sqlite-migrate authorizes applying them"
            }
            Self::MigrationMismatch => "database migration history does not match this build",
            Self::ForeignSchema => "database holds tables this service did not create",
            Self::MigrationFailed => "database migration failed and was rolled back",
            Self::Busy => "database stayed locked for the whole bounded wait",
            Self::Corrupt => "database content is not valid service state",
            Self::Unavailable => "database is unavailable",
        }
    }
}

/// The outcome of one compare-and-commit transaction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SqliteCommit {
    Committed,
    /// Another connection committed first. Nothing was written.
    Conflict,
    /// The lock was not available within the bounded wait. Nothing was written.
    Busy,
    /// The transaction failed and was rolled back.
    RolledBack,
    /// `COMMIT` failed in a way that does not prove either outcome. The next
    /// read from the database decides.
    Uncertain,
}

/// Admit one file name, without consulting the filesystem.
pub fn validate_name(name: &str) -> Result<(), SqliteRefusal> {
    if name.contains(['/', '\\']) || name == "." || name == ".." {
        return Err(SqliteRefusal::OutsideRoot);
    }
    let stem = name
        .strip_suffix(NAME_SUFFIX)
        .ok_or(SqliteRefusal::InvalidName)?;
    let portable = stem
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'));
    if name.len() > MAX_NAME_BYTES
        || !portable
        || !stem
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_alphanumeric())
    {
        return Err(SqliteRefusal::InvalidName);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_leave_the_state_directory() {
        assert_eq!(validate_name("service.sqlite"), Ok(()));
        for name in ["../a.sqlite", "/tmp/a.sqlite", "sub/a.sqlite", "a\\b", ".."] {
            assert_eq!(validate_name(name), Err(SqliteRefusal::OutsideRoot));
        }
        let long = format!("{}.sqlite", "a".repeat(MAX_NAME_BYTES));
        for name in [
            "",
            ".sqlite",
            "service.db",
            "service.sqlite-journal",
            "file:a.sqlite",
            "-a.sqlite",
            "a\0.sqlite",
            long.as_str(),
        ] {
            assert_eq!(validate_name(name), Err(SqliteRefusal::InvalidName));
        }
    }
}
