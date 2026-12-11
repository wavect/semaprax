use crate::diagnostic::Diagnostic;

pub(super) fn option_error(m: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-PL501", m.into())
}
pub(super) fn confusion_error(m: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-PL504", m.into())
}
pub(super) fn cycle_error(m: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-PL505", m.into())
}
pub(super) fn replay_error(m: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-PL507", m.into())
}
