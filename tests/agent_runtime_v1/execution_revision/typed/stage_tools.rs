//! The integration harness links the production library, so the unit-test
//! subprocess mutex does not apply. Keep these migration runs from competing
//! for the fixed process deadline while other tests continue in parallel.
use semaprax::agent_lifecycle::iterative::effects::{NativeTargetHost, WasmTargetHost};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

pub(super) struct StageTools {
    _guard: MutexGuard<'static, ()>,
}

impl StageTools {
    pub(super) fn acquire() -> Self {
        static STAGES: Mutex<()> = Mutex::new(());
        Self {
            _guard: STAGES
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        }
    }

    pub(super) fn clang_paths(&self) -> impl Iterator<Item = PathBuf> {
        paths("SEMAPRAX_TEST_NATIVE_STAGE_CLANG", "clang")
    }

    pub(super) fn native(&self) -> Option<NativeTargetHost> {
        self.clang_paths()
            .find_map(|path| NativeTargetHost::open(path).ok())
    }

    pub(super) fn wasm(&self) -> Option<WasmTargetHost> {
        paths("SEMAPRAX_TEST_WASM_STAGE_NODE", "node")
            .find_map(|path| WasmTargetHost::open(path).ok())
    }
}

fn paths(variable: &str, name: &'static str) -> impl Iterator<Item = PathBuf> {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .into_iter()
        .chain(
            ["/usr/bin", "/usr/local/bin", "/opt/homebrew/bin"]
                .map(|dir| PathBuf::from(dir).join(name)),
        )
}
