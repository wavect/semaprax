//! The same interface for builds without a SQLite driver. The store holds an
//! uninhabited value, so no such build can construct one.

use std::convert::Infallible;
use std::path::Path;

use semaprax_native_rust_interop_platform::HeldDirectory;

use super::super::state::ServiceState;
use super::{validate_name, SqliteAccess, SqliteCommit, SqliteRefusal};

pub struct SqliteStateStore(Infallible);

impl SqliteStateStore {
    pub fn open(
        _root: &HeldDirectory,
        _root_path: &Path,
        name: &str,
        _access: SqliteAccess,
    ) -> Result<Self, SqliteRefusal> {
        validate_name(name)?;
        Err(SqliteRefusal::DriverUnavailable)
    }

    pub fn load_if_changed(
        &self,
        _digest: Option<&str>,
    ) -> Result<Option<(ServiceState, String)>, SqliteRefusal> {
        match self.0 {}
    }

    pub fn commit(
        &self,
        _base: &ServiceState,
        _base_digest: &str,
        _next: &ServiceState,
        _next_digest: &str,
    ) -> SqliteCommit {
        match self.0 {}
    }
}
