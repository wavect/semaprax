//! The only `unsafe` in the SQLite adapter: a small owned connection over the
//! operating system's `sqlite3` library.
//!
//! Statements are fixed `CStr` literals. Every value reaches SQLite through a
//! bound parameter; there is no interface that interpolates a value into SQL.

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr::NonNull;

#[repr(C)]
struct RawConnection {
    _opaque: [u8; 0],
}

#[repr(C)]
struct RawStatement {
    _opaque: [u8; 0],
}

type Destructor = Option<unsafe extern "C" fn(*mut c_void)>;

#[link(name = "sqlite3")]
extern "C" {
    fn sqlite3_libversion_number() -> c_int;
    fn sqlite3_open_v2(
        filename: *const c_char,
        connection: *mut *mut RawConnection,
        flags: c_int,
        vfs: *const c_char,
    ) -> c_int;
    fn sqlite3_close_v2(connection: *mut RawConnection) -> c_int;
    fn sqlite3_busy_timeout(connection: *mut RawConnection, milliseconds: c_int) -> c_int;
    fn sqlite3_get_autocommit(connection: *mut RawConnection) -> c_int;
    fn sqlite3_changes(connection: *mut RawConnection) -> c_int;
    fn sqlite3_prepare_v2(
        connection: *mut RawConnection,
        sql: *const c_char,
        bytes: c_int,
        statement: *mut *mut RawStatement,
        tail: *mut *const c_char,
    ) -> c_int;
    fn sqlite3_bind_int64(statement: *mut RawStatement, index: c_int, value: i64) -> c_int;
    fn sqlite3_bind_text(
        statement: *mut RawStatement,
        index: c_int,
        value: *const c_char,
        bytes: c_int,
        destructor: Destructor,
    ) -> c_int;
    fn sqlite3_step(statement: *mut RawStatement) -> c_int;
    fn sqlite3_finalize(statement: *mut RawStatement) -> c_int;
    fn sqlite3_column_count(statement: *mut RawStatement) -> c_int;
    fn sqlite3_column_type(statement: *mut RawStatement, column: c_int) -> c_int;
    fn sqlite3_column_int64(statement: *mut RawStatement, column: c_int) -> i64;
    fn sqlite3_column_text(statement: *mut RawStatement, column: c_int) -> *const u8;
    fn sqlite3_column_bytes(statement: *mut RawStatement, column: c_int) -> c_int;
}

const OK: c_int = 0;
const BUSY: c_int = 5;
const LOCKED: c_int = 6;
const CORRUPT: c_int = 11;
const NOT_A_DATABASE: c_int = 26;
const ROW: c_int = 100;
const DONE: c_int = 101;
const TYPE_INTEGER: c_int = 1;
const TYPE_TEXT: c_int = 3;
const OPEN_READWRITE: c_int = 0x0000_0002;
const OPEN_FULLMUTEX: c_int = 0x0001_0000;
const OPEN_NOFOLLOW: c_int = 0x0100_0000;

/// 3.31.0 introduced `SQLITE_OPEN_NOFOLLOW`, which this adapter relies on.
const MINIMUM_VERSION: c_int = 3_031_000;
/// No stored text column is larger than this, so a longer one is corruption.
const MAX_TEXT_BYTES: usize = 4_096;

/// A failed SQLite operation, reduced to what the adapter must distinguish.
/// SQLite's message text is dropped here because it can quote stored values.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Fault {
    /// Another connection held the lock for the whole bounded wait.
    Busy,
    /// The file is not an intact database, or a row has an unexpected shape.
    Corrupt,
    /// Any other refusal, including constraints and I/O failures.
    Failed,
}

impl Fault {
    fn from_code(code: c_int) -> Self {
        // The low byte is the primary code whether or not extended result
        // codes are enabled by the platform build.
        match code & 0xff {
            BUSY | LOCKED => Self::Busy,
            CORRUPT | NOT_A_DATABASE => Self::Corrupt,
            _ => Self::Failed,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Value<'a> {
    Int(i64),
    Text(&'a str),
}

pub(super) enum Cell {
    Int(i64),
    Text(String),
}

impl Cell {
    pub(super) fn int(&self) -> Result<i64, Fault> {
        match self {
            Self::Int(value) => Ok(*value),
            Self::Text(_) => Err(Fault::Corrupt),
        }
    }

    pub(super) fn text(&self) -> Result<&str, Fault> {
        match self {
            Self::Text(value) => Ok(value),
            Self::Int(_) => Err(Fault::Corrupt),
        }
    }
}

/// An owned connection. The raw pointer keeps it confined to one thread.
pub(super) struct Connection {
    raw: NonNull<RawConnection>,
}

struct Statement {
    raw: NonNull<RawStatement>,
}

impl Drop for Statement {
    fn drop(&mut self) {
        // SAFETY: this guard owns the statement and finalizes it once.
        unsafe { sqlite3_finalize(self.raw.as_ptr()) };
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // SAFETY: statements never outlive `query`, so none remain. Closing
        // rolls back a transaction that was left open.
        unsafe { sqlite3_close_v2(self.raw.as_ptr()) };
    }
}

pub(super) fn library_is_supported() -> bool {
    // SAFETY: takes no arguments and reads a library constant.
    unsafe { sqlite3_libversion_number() >= MINIMUM_VERSION }
}

impl Connection {
    /// Open an existing file without following symbolic links. This never
    /// creates a database and never enables URI filenames.
    pub(super) fn open(path: &Path, busy_milliseconds: c_int) -> Result<Self, Fault> {
        let path = CString::new(path.as_os_str().as_bytes()).map_err(|_| Fault::Failed)?;
        let mut raw = std::ptr::null_mut();
        // SAFETY: `path` is NUL-terminated and `raw` is a valid out pointer.
        let code = unsafe {
            sqlite3_open_v2(
                path.as_ptr(),
                &mut raw,
                OPEN_READWRITE | OPEN_FULLMUTEX | OPEN_NOFOLLOW,
                std::ptr::null(),
            )
        };
        // SQLite can return a handle even on failure; own it before checking.
        let connection = Self {
            raw: NonNull::new(raw).ok_or(Fault::Failed)?,
        };
        if code != OK {
            return Err(Fault::from_code(code));
        }
        // SAFETY: the connection is open and owned.
        let code = unsafe { sqlite3_busy_timeout(connection.raw.as_ptr(), busy_milliseconds) };
        if code != OK {
            return Err(Fault::from_code(code));
        }
        Ok(connection)
    }

    /// Whether no transaction is open.
    pub(super) fn is_idle(&self) -> bool {
        // SAFETY: the connection is open and owned.
        unsafe { sqlite3_get_autocommit(self.raw.as_ptr()) != 0 }
    }

    /// Run one statement to completion and return the changed-row count.
    pub(super) fn execute(&self, sql: &CStr, values: &[Value<'_>]) -> Result<i64, Fault> {
        // Some pragmas answer with one row, which is read and discarded.
        self.query(sql, values, 1)?;
        // SAFETY: the connection is open and owned.
        Ok(i64::from(unsafe { sqlite3_changes(self.raw.as_ptr()) }))
    }

    /// Run one statement and return at most `max_rows` rows. A longer result
    /// is refused rather than truncated.
    pub(super) fn query(
        &self,
        sql: &CStr,
        values: &[Value<'_>],
        max_rows: usize,
    ) -> Result<Vec<Vec<Cell>>, Fault> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: `sql` is NUL-terminated and `raw` is a valid out pointer.
        let code = unsafe {
            sqlite3_prepare_v2(
                self.raw.as_ptr(),
                sql.as_ptr(),
                -1,
                &mut raw,
                std::ptr::null_mut(),
            )
        };
        if code != OK {
            return Err(Fault::from_code(code));
        }
        let statement = Statement {
            raw: NonNull::new(raw).ok_or(Fault::Failed)?,
        };
        for (index, value) in values.iter().enumerate() {
            let index = c_int::try_from(index + 1).map_err(|_| Fault::Failed)?;
            let code = match value {
                // SAFETY: the statement is live; SQLite checks the index.
                Value::Int(value) => unsafe {
                    sqlite3_bind_int64(statement.raw.as_ptr(), index, *value)
                },
                Value::Text(text) => {
                    let bytes = c_int::try_from(text.len()).map_err(|_| Fault::Failed)?;
                    // SAFETY: a null destructor means SQLite borrows the
                    // bytes. `values` outlives `statement`, which is
                    // finalized before this function returns.
                    unsafe {
                        sqlite3_bind_text(
                            statement.raw.as_ptr(),
                            index,
                            text.as_ptr().cast(),
                            bytes,
                            None,
                        )
                    }
                }
            };
            if code != OK {
                return Err(Fault::from_code(code));
            }
        }
        let mut rows = Vec::new();
        loop {
            // SAFETY: the statement is live and has not returned DONE.
            match unsafe { sqlite3_step(statement.raw.as_ptr()) } {
                DONE => return Ok(rows),
                ROW if rows.len() < max_rows => rows.push(read_row(&statement)?),
                ROW => return Err(Fault::Corrupt),
                code => return Err(Fault::from_code(code)),
            }
        }
    }
}

fn read_row(statement: &Statement) -> Result<Vec<Cell>, Fault> {
    let raw = statement.raw.as_ptr();
    // SAFETY: the statement is live and positioned on a row.
    let columns = unsafe { sqlite3_column_count(raw) };
    let mut row = Vec::new();
    for column in 0..columns {
        // SAFETY: `column` is in range for the current row.
        match unsafe { sqlite3_column_type(raw, column) } {
            TYPE_INTEGER => {
                // SAFETY: as above.
                row.push(Cell::Int(unsafe { sqlite3_column_int64(raw, column) }));
            }
            TYPE_TEXT => {
                // SAFETY: as above. SQLite documents text-then-bytes as the
                // safe order; the pointer stays valid until the next step.
                let (pointer, length) = unsafe {
                    let pointer = sqlite3_column_text(raw, column);
                    (pointer, sqlite3_column_bytes(raw, column))
                };
                let length = usize::try_from(length).map_err(|_| Fault::Corrupt)?;
                if pointer.is_null() || length > MAX_TEXT_BYTES {
                    return Err(Fault::Corrupt);
                }
                // SAFETY: SQLite reports `length` initialized bytes here.
                let bytes = unsafe { std::slice::from_raw_parts(pointer, length) };
                let text = std::str::from_utf8(bytes).map_err(|_| Fault::Corrupt)?;
                row.push(Cell::Text(text.to_owned()));
            }
            _ => return Err(Fault::Corrupt),
        }
    }
    Ok(row)
}
