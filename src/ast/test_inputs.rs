//! The inputs a test function declares for itself, and the outputs it expects
//! (`docs/PROJECT-TEST-CASES-V1.md`, "Declared inputs").

use super::{Expr, ExprKind, Function, SessionProtocolFollowsClause, Span, Type};

/// A rare addition to a function's signature. The variants exclude each other:
/// a `follows` clause needs an endpoint parameter, a test has none, and a law
/// takes neither.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FunctionAnnex {
    Follows(SessionProtocolFollowsClause),
    TestInputs(TestInputs),
    /// A `law` declaration: `ensures` is `result`, the value of the body.
    Law,
    /// The function is the predicate of a named scalar refinement.
    Refinement,
    /// Names on the signature and the matching leading contract calls.
    Refined {
        inputs: Vec<(usize, String)>,
        result: Option<String>,
    },
    /// A single type parameter constrained by a local protocol name.
    ProtocolBound(String),
    /// A single type parameter constrained to records with these fields.
    FieldBound(Vec<FieldRequirement>),
}

/// One `name: Type` after `has` in `fn f<T: has name: Type>`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FieldRequirement {
    pub name: String,
    pub ty: Type,
}

/// The `@given_…` and `@expect_…` attributes in source order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TestInputs {
    pub items: Vec<TestInput>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TestInput {
    pub kind: TestInputKind,
    pub values: Vec<String>,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TestInputKind {
    GivenFile,
    GivenEnv,
    GivenStdin,
    GivenArgs,
    GivenClock,
    ExpectStdout,
    ExpectStderr,
    ExpectFile,
    ExpectCalled,
    ExpectNotCalled,
    ExpectFollowedBy,
    ExpectCallCount,
}

impl TestInputKind {
    const ALL: [Self; 12] = [
        Self::GivenFile,
        Self::GivenEnv,
        Self::GivenStdin,
        Self::GivenArgs,
        Self::GivenClock,
        Self::ExpectStdout,
        Self::ExpectStderr,
        Self::ExpectFile,
        Self::ExpectCalled,
        Self::ExpectNotCalled,
        Self::ExpectFollowedBy,
        Self::ExpectCallCount,
    ];

    /// The attribute's name without `@`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::GivenFile => "given_file",
            Self::GivenEnv => "given_env",
            Self::GivenStdin => "given_stdin",
            Self::GivenArgs => "given_args",
            Self::GivenClock => "given_clock",
            Self::ExpectStdout => "expect_stdout",
            Self::ExpectStderr => "expect_stderr",
            Self::ExpectFile => "expect_file",
            Self::ExpectCalled => "expect_called",
            Self::ExpectNotCalled => "expect_not_called",
            Self::ExpectFollowedBy => "expect_followed_by",
            Self::ExpectCallCount => "expect_call_count",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// The attribute as it is written.
    pub const fn shape(self) -> &'static str {
        match self {
            Self::GivenFile => "@given_file(\"path\", \"text\")",
            Self::GivenEnv => "@given_env(\"NAME\", \"value\")",
            Self::GivenStdin => "@given_stdin(\"text\")",
            Self::GivenArgs => "@given_args(\"first\", \"second\")",
            Self::GivenClock => "@given_clock(\"1700000000123\")",
            Self::ExpectStdout => "@expect_stdout(\"text\")",
            Self::ExpectStderr => "@expect_stderr(\"text\")",
            Self::ExpectFile => "@expect_file(\"path\", \"text\")",
            Self::ExpectCalled => "@expect_called(\"file_read a.txt\")",
            Self::ExpectNotCalled => "@expect_not_called(\"file_write_new\")",
            Self::ExpectFollowedBy => "@expect_followed_by(\"stdin_read\", \"stdout_write\")",
            Self::ExpectCallCount => "@expect_call_count(\"file_read\", \"2\")",
        }
    }

    /// Whether the attribute takes `count` strings. The inputs with one text
    /// take several answers for it.
    pub const fn takes(self, count: usize) -> bool {
        match self {
            Self::GivenArgs => true,
            Self::GivenFile | Self::GivenEnv => count >= 2,
            Self::GivenStdin => count >= 1,
            Self::ExpectFile | Self::ExpectFollowedBy | Self::ExpectCallCount => count == 2,
            Self::GivenClock
            | Self::ExpectStdout
            | Self::ExpectStderr
            | Self::ExpectCalled
            | Self::ExpectNotCalled => count == 1,
        }
    }
}

impl Function {
    /// The local protocol named by `fn f<T: Protocol>`.
    pub fn protocol_bound(&self) -> Option<&str> {
        match self.follows.as_deref() {
            Some(FunctionAnnex::ProtocolBound(name)) => Some(name),
            _ => None,
        }
    }

    /// The fields required by `fn f<T: has name: Type>`.
    pub fn field_bound(&self) -> Option<&[FieldRequirement]> {
        match self.follows.as_deref() {
            Some(FunctionAnnex::FieldBound(fields)) => Some(fields),
            _ => None,
        }
    }

    /// The `follows session protocol` clause.
    pub fn session_follows(&self) -> Option<&SessionProtocolFollowsClause> {
        match self.follows.as_deref() {
            Some(FunctionAnnex::Follows(clause)) => Some(clause),
            _ => None,
        }
    }

    /// The inputs this test declares for itself.
    pub fn test_inputs(&self) -> Option<&TestInputs> {
        match self.follows.as_deref() {
            Some(FunctionAnnex::TestInputs(inputs)) => Some(inputs),
            _ => None,
        }
    }

    /// Whether this is a `law` (`docs/FILE-LAWS-V1.md`).
    pub fn is_law(&self) -> bool {
        matches!(self.follows.as_deref(), Some(FunctionAnnex::Law))
    }

    /// What a law states: its body, or the value of a body without statements.
    pub fn proposition(&self) -> &Expr {
        match &self.body.kind {
            ExprKind::Block { statements, tail } if statements.is_empty() => tail,
            _ => &self.body,
        }
    }

    /// The text of one `ensures` clause. A law states its proposition.
    pub(crate) fn ensures_text(&self, index: usize) -> String {
        let clause = if self.is_law() {
            self.proposition()
        } else {
            &self.ensures[index]
        };
        crate::format::expr(clause, 0)
    }
}
