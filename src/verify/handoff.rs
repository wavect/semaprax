//! A parsed program together with the fact that it passed verification.
//!
//! The type owns the exact program that was checked and lends it only
//! immutably, so no other AST can take its place. It holds no HIR: resolution
//! still runs, with all its own checks, where the backend asks for it.

use super::inspect;
use crate::ast::Program;
use crate::diagnostic::Diagnostic;

/// A program without verification errors. Only [`VerifiedSource::check`]
/// makes one.
#[derive(Debug)]
pub struct VerifiedSource {
    program: Program,
    /// Protocol lowering left the program alone, so verification saw
    /// `program` itself and not a rewritten copy.
    direct: bool,
}

impl VerifiedSource {
    /// Verify `program` and keep it. A refusal returns every diagnostic of
    /// [`super::verify`], in its order.
    pub fn check(program: Program) -> Result<Self, Vec<Diagnostic>> {
        let (diagnostics, lowered) = inspect(&program);
        if diagnostics.iter().any(|item| item.severity.is_error()) {
            return Err(diagnostics);
        }
        Ok(Self {
            program,
            direct: !lowered,
        })
    }

    pub fn program(&self) -> &Program {
        &self.program
    }

    /// Give up the verified status and keep the program.
    pub fn into_program(self) -> Program {
        self.program
    }

    /// The program, where it is the very one the source verifier accepted.
    pub(crate) fn directly_verified(&self) -> Option<&Program> {
        self.direct.then_some(&self.program)
    }
}

#[cfg(test)]
thread_local! {
    static SOURCE_PASSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(super) fn count_source_pass() {
    SOURCE_PASSES.with(|passes| passes.set(passes.get() + 1));
}

#[cfg(test)]
mod tests {
    use super::{VerifiedSource, SOURCE_PASSES};
    use crate::ast::Program;
    use crate::codegen;
    use crate::diagnostic::Diagnostic;

    const CALCULATION: &str = r#"module handoff.calculation;

@id("app.main")
fn main() -> i64 { 40 + 2 }
"#;
    const PRINTING: &str = r#"module handoff.printing;

@id("app.main")
fn main() -> i64
{
    println("edit-1");
    0
}
"#;
    const OWNING_CLOSURE: &str = r#"module handoff.owning;

@id("owning.checksum") fn checksum(payload: own Bytes) -> i64 {
    42
}

@id("app.main") fn main() -> i64 {
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { checksum(payload) };
    clo()
}
"#;
    const PROTOCOL_BOUND: &str = r#"module handoff.protocol;

@id("geometry.point")
record Point { @id("geometry.point.x") x: i64, }

@id("geometry.read-x")
protocol ReadX {
    @id("geometry.read-x.get")
    fn get(self: Self) -> i64;
}

@id("geometry.point.read-x")
impl "geometry.read-x" for "geometry.point" {
    "geometry.read-x.get" = "geometry.point.get";
}

@id("geometry.point.get")
fn get(point: Point) -> i64 { point.x }

@id("geometry.total")
fn total<T: ReadX>(a: T, b: T) -> i64 {
    a.get() + b.get()
}

@id("app.main")
fn main() -> i64 { total<Point>(Point { x: 4 }, Point { x: 7 }) }
"#;

    fn parse(source: &str) -> Program {
        crate::parse(source, "handoff.spx").unwrap()
    }

    /// The source passes of one check and emission, whose C must be that of
    /// the route that verifies again.
    fn passes(
        source: &str,
        verified: fn(&VerifiedSource) -> Result<String, Diagnostic>,
        ordinary: fn(&Program) -> Result<String, Diagnostic>,
    ) -> usize {
        let program = parse(source);
        let expected = ordinary(&program).unwrap();
        SOURCE_PASSES.with(|passes| passes.set(0));
        let checked = VerifiedSource::check(program).unwrap();
        assert_eq!(SOURCE_PASSES.with(|passes| passes.get()), 1);
        assert_eq!(verified(&checked).unwrap(), expected);
        SOURCE_PASSES.with(|passes| passes.get())
    }

    #[test]
    fn simple_programs_are_source_verified_once() {
        assert_eq!(
            passes(CALCULATION, codegen::emit_verified_c, codegen::emit_c),
            1
        );
        // `println` implies the permit that selects the command emitter.
        assert!(crate::source_command::runs_as_command(
            &parse(PRINTING).permits
        ));
        assert_eq!(
            passes(
                PRINTING,
                codegen::emit_verified_c_with_source_command,
                codegen::emit_c_with_source_command,
            ),
            1
        );
    }

    #[test]
    fn rewritten_programs_are_verified_again() {
        for source in [OWNING_CLOSURE, PROTOCOL_BOUND] {
            assert_eq!(passes(source, codegen::emit_verified_c, codegen::emit_c), 2);
        }
    }

    #[test]
    fn refused_program_keeps_its_diagnostics_and_gets_no_handoff() {
        let program = parse(&CALCULATION.replace("40 + 2", "absent + true"));
        let rows = |items: &[Diagnostic]| items.iter().map(Diagnostic::json).collect::<Vec<_>>();
        let expected = rows(&crate::verify::verify(&program));
        assert!(!expected.is_empty());
        assert_eq!(rows(&VerifiedSource::check(program).unwrap_err()), expected);
    }
}
