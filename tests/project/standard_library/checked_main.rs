//! Compile each package's fixture with its own source builder and diagnostic path.
use semaprax::{format, hir, parse, verify};

pub(super) struct CheckedMain {
    label: &'static str,
    source: fn(&str) -> String,
}

impl CheckedMain {
    pub(super) const fn new(label: &'static str, source: fn(&str) -> String) -> Self {
        Self { label, source }
    }

    pub(super) fn canonical(&self, main: &str) -> String {
        let path = format!("{}.spx", self.label);
        let program = parse(&(self.source)(main), &path)
            .unwrap_or_else(|errors| panic!("{path} fixture parse failed: {errors:?}"));
        let diagnostics = verify::verify(&program);
        assert!(
            diagnostics
                .iter()
                .all(|diagnostic| !diagnostic.severity.is_error()),
            "{path} fixture source diagnostics: {diagnostics:?}"
        );
        let canonical = format::canonical(&program);
        let reparsed = parse(&canonical, &path)
            .unwrap_or_else(|errors| panic!("{path} canonical fixture parse failed: {errors:?}"));
        assert_eq!(format::canonical(&reparsed), canonical, "{path}");
        hir::resolve(&reparsed)
            .unwrap_or_else(|errors| panic!("{path} fixture resolution failed: {errors:?}"));
        canonical
    }

    #[track_caller]
    fn outcome(&self, main: &str, returned: bool) -> serde_json::Value {
        let result = super::interpret_main(&self.canonical(main), self.label);
        assert_eq!(
            result.returned, returned,
            "{}: {}",
            self.label, result.envelope
        );
        serde_json::from_str(&result.envelope).expect("envelope JSON")
    }

    #[track_caller]
    pub(super) fn returns(&self, main: &str, expected: &str) {
        let document = self.outcome(main, true);
        assert_eq!(
            document["payload"]["outcome"]["value"].as_str(),
            Some(expected),
            "{document}"
        );
    }

    #[track_caller]
    pub(super) fn fails_contract(&self, main: &str) {
        let document = self.outcome(main, false);
        let outcome = &document["payload"]["outcome"];
        assert_eq!(outcome["kind"], "failed", "{document}");
        assert_eq!(outcome["status"]["class"], "contract", "{document}");
    }
}
