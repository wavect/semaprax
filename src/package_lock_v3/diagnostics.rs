use crate::diagnostic::Diagnostic;

pub(super) fn option_error(m: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-PL601", m.into())
}
pub(super) fn confusion_error(m: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-PL604", m.into())
}
pub(super) fn cycle_error(m: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-PL605", m.into())
}
pub(super) fn replay_error(m: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-PL607", m.into())
}
