use std::path::PathBuf;

pub(super) fn temporary(label: &str) -> PathBuf {
    crate::temp_dir::reserve_in(&std::env::temp_dir(), &format!("standard-library-{label}"))
}
