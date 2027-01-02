//! Prints without texts: the scalar module of a program that prints only
//! literals and `i64` values.
//!
//! The default Web package normally lowers a program that prints with the text
//! runtime. A program whose only texts are the arguments of its print statements
//! needs none. It gets the module of a scalar program, without a memory, and two
//! more imports that append to the staged output of the running call. The Kernel
//! file proof reads this shape; `proofs/kernel-stack/README.md` lists what it
//! assumes about the two imports.
//!
//! [`prepare`] replaces each print statement
//!
//! ```text
//! println("n = " + string_from_i64(n + 1));
//! ```
//!
//! by one local for each number and one marker expression, whose pieces it keeps
//! aside. The pieces are written after the last argument is evaluated, so a print
//! in an argument comes first, as with a text. How a print is cut into pieces is
//! not observable: a failed call publishes nothing, and the budget counts bytes.
//!
//! Every other program, and one that the scalar lowering refuses, gets the module
//! it had before.

use std::collections::{HashMap, HashSet};

use super::*;
use crate::hir::{
    is_scalar_resolved_type, OwnershipMode, ResolvedBinding, ResolvedFunction,
    ResolvedHostCommandOperation as Op,
};
use crate::literal_format::Piece as Fragment;
use crate::string_ops::StringOp;

/// `spx_print_literal_v1(word: i64, count: i32)` appends the lowest `count % 16`
/// bytes of `word`, the lowest first. `spx_print_i64_v1(value: i64, stream: i32)`
/// appends the decimal digits of `value`. Bit 4 of `count`, and `stream`, choose
/// stderr.
pub(super) const IMPORT_NAMES: [&str; 2] = ["spx_print_literal_v1", "spx_print_i64_v1"];
pub(super) const IMPORT_COUNT: u32 = IMPORT_NAMES.len() as u32;
const LITERAL: u32 = SCALAR_IMPORT_COUNT;
const NUMBER: u32 = SCALAR_IMPORT_COUNT + 1;
const STDERR_WORD: i32 = 16;
/// Literal bytes of one program. Eight of them take up to 15 bytes of code, so
/// a program with long texts is smaller with a data segment.
const MAX_LITERAL_BYTES: usize = 65_536;

const RUNTIME: &str = include_str!("print_calls_runtime.js");

enum Piece {
    Literal(String),
    Number(ValueId),
}

struct Print {
    stderr: bool,
    pieces: Vec<Piece>,
}

/// The print statements of a rewritten program.
pub(super) struct Prints {
    /// Keyed by the marker expression.
    prints: HashMap<String, Print>,
    /// Call frames of each function as written, in program order. The marker is
    /// smaller than the texts it replaces, and every engine counts those.
    pub(super) units: Vec<u32>,
}

/// A module of this shape and the program that was lowered.
pub(super) struct PrintCalls {
    pub(super) program: ResolvedProgram,
    pub(super) module: Vec<u8>,
}

/// The module of `program` when it qualifies.
pub(super) fn prepare(program: &ResolvedProgram) -> Option<PrintCalls> {
    if !admits(program) {
        return None;
    }
    let mut rewriter = Rewriter {
        functions: program.functions.iter().map(|item| &item.id).collect(),
        owner: "",
        numbers: 0,
        literal_bytes: 0,
        counts: HashSet::new(),
        prints: HashMap::new(),
    };
    let mut rewritten = program.clone();
    for (function, source) in rewritten.functions.iter_mut().zip(&program.functions) {
        rewriter.owner = source.id.as_str();
        rewriter.numbers = 0;
        rewriter.function(function)?;
    }
    // Only a valid program is lowered; the text lowering reports any other.
    aggregate::conversions::validate_public_profile(program, false).ok()?;
    if hir::validate_with_static_text(program).ok()? {
        return None;
    }
    let prints = Prints {
        prints: rewriter.prints,
        units: program
            .functions
            .iter()
            .map(|item| hir::call_units::call_units(&program.declarations, item))
            .collect(),
    };
    let module = {
        let _scope = crate::program_scope::enter(&rewritten);
        emit_scalar_module(&rewritten, &[], &[], Vec::new(), false, Some(&prints)).ok()?
    };
    Some(PrintCalls {
        program: rewritten,
        module,
    })
}

/// What the program declares, apart from its bodies.
fn admits(program: &ResolvedProgram) -> bool {
    program
        .permits
        .iter()
        .all(|effect| aggregate::text_output::is_effect(effect))
        && program.agents.is_empty()
        && program
            .interfaces
            .iter()
            .all(|item| item.imports.is_empty())
        && program.function_instances.is_empty()
        && !has_authored_aggregate(program)
        && program.functions.iter().all(|function| {
            function.yields.is_none()
                && is_scalar_resolved_type(&function.return_type)
                && function
                    .params
                    .iter()
                    .all(|param| is_scalar_resolved_type(&param.ty))
        })
}

struct Rewriter<'a> {
    functions: HashSet<&'a DeclarationId>,
    /// The function whose body is rewritten, and how many numbers it printed.
    owner: &'a str,
    numbers: usize,
    literal_bytes: usize,
    /// The names of byte counts, which no expression may read.
    counts: HashSet<ValueId>,
    prints: HashMap<String, Print>,
}

impl Rewriter<'_> {
    fn function(&mut self, function: &mut ResolvedFunction) -> Option<()> {
        for contract in function.requires.iter_mut().chain(&mut function.ensures) {
            self.scalar(contract)?;
        }
        self.scalar(&mut function.body)?;
        // The texts were the only owned values.
        function.cleanup_plan.slots.clear();
        for exit in &mut function.cleanup_plan.exits {
            exit.finalize_in_order.clear();
        }
        Some(())
    }

    /// Accept an expression of the scalar lowering and rewrite its prints.
    /// Forms that are not listed keep the whole program on the text lowering.
    fn scalar(&mut self, expression: &mut ResolvedExpr) -> Option<()> {
        if expression.ty != ResolvedType::Never && !is_scalar_resolved_type(&expression.ty) {
            return None;
        }
        match &mut expression.kind {
            ResolvedExprKind::Int(_)
            | ResolvedExprKind::Int32(_)
            | ResolvedExprKind::Char(_)
            | ResolvedExprKind::Uint8(_)
            | ResolvedExprKind::Uint32(_)
            | ResolvedExprKind::Usize(_)
            | ResolvedExprKind::Float32(_)
            | ResolvedExprKind::Float64(_)
            | ResolvedExprKind::Bool(_) => Some(()),
            ResolvedExprKind::Place(place) => {
                (place.projections.is_empty() && !self.counts.contains(&place.root)).then_some(())
            }
            ResolvedExprKind::Unary { value, .. } => self.scalar(value),
            ResolvedExprKind::Binary { left, right, .. } => {
                self.scalar(left)?;
                self.scalar(right)
            }
            ResolvedExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                self.scalar(condition)?;
                self.scalar(then_branch)?;
                self.scalar(else_branch)
            }
            ResolvedExprKind::Match {
                scrutinee, arms, ..
            } => {
                self.scalar(scrutinee)?;
                for arm in arms {
                    if !arm.pattern_is_literal_or_irrefutable() {
                        return None;
                    }
                    if let Some(guard) = &mut arm.guard {
                        self.scalar(guard)?;
                    }
                    self.scalar(&mut arm.value)?;
                }
                Some(())
            }
            ResolvedExprKind::LexicalExit { value, .. } => match value {
                Some(value) => self.scalar(value),
                None => Some(()),
            },
            ResolvedExprKind::Call {
                callee,
                instance: None,
                args,
                ..
            } => {
                let known = self.functions.contains(&*callee)
                    || crate::string_ops::by_id(callee.as_str())
                        .is_some_and(StringOp::is_direct_scalar);
                if !known {
                    return None;
                }
                args.iter_mut().try_for_each(|arg| self.scalar(arg))
            }
            ResolvedExprKind::Block { statements, tail } => {
                self.statements(statements)?;
                self.scalar(tail)
            }
            _ => None,
        }
    }

    fn statements(&mut self, statements: &mut Vec<ResolvedStatement>) -> Option<()> {
        for mut statement in std::mem::take(statements) {
            match &mut statement {
                ResolvedStatement::Let { binding, value, .. } => {
                    if let Some((stderr, text)) = printed(value) {
                        let mut print = Print {
                            stderr,
                            pieces: Vec::new(),
                        };
                        self.text(text, &mut print.pieces, statements)?;
                        self.counts.insert(binding.id.clone());
                        self.prints.insert(value.id.as_str().to_owned(), print);
                        value.kind =
                            ResolvedExprKind::HostCommandCall(hir::ResolvedHostCommandCall {
                                expression: value.id.clone(),
                                operation: if stderr {
                                    Op::StderrAppend
                                } else {
                                    Op::StdoutAppend
                                },
                                args: Vec::new(),
                            });
                    } else {
                        self.scalar(value)?;
                    }
                }
                ResolvedStatement::Assign {
                    binding,
                    field: None,
                    value,
                    ..
                } => {
                    if self.counts.contains(&binding.id) {
                        return None;
                    }
                    self.scalar(value)?;
                }
                ResolvedStatement::Assign { .. } => return None,
                ResolvedStatement::CopyDiscard { value, .. } => self.scalar(value)?,
                ResolvedStatement::Unsafe { body, .. } => self.scalar(body)?,
                ResolvedStatement::While {
                    condition, body, ..
                }
                | ResolvedStatement::LexicalWhile {
                    condition, body, ..
                } => {
                    self.scalar(condition)?;
                    self.scalar(body)?;
                }
            }
            statements.push(statement);
        }
        Some(())
    }

    /// Append the pieces of one text, and to `statements` a local for each
    /// number, in evaluation order.
    fn text(
        &mut self,
        text: ResolvedExpr,
        pieces: &mut Vec<Piece>,
        statements: &mut Vec<ResolvedStatement>,
    ) -> Option<()> {
        if text.ty != ResolvedType::String {
            return None;
        }
        match text.kind {
            ResolvedExprKind::String(literal) => self.literal(&literal, pieces),
            ResolvedExprKind::Call {
                callee,
                instance: None,
                args,
                ..
            } => match crate::string_ops::by_id(callee.as_str())? {
                StringOp::Concat => {
                    let [left, right] = <[ResolvedExpr; 2]>::try_from(args).ok()?;
                    self.text(left, pieces, statements)?;
                    self.text(right, pieces, statements)
                }
                StringOp::FromI64 => {
                    let [value] = <[ResolvedExpr; 1]>::try_from(args).ok()?;
                    self.number(value, pieces, statements)
                }
                _ => None,
            },
            ResolvedExprKind::LiteralFormat { template, args } => {
                let (fragments, fields) =
                    crate::literal_format::scan_for_rendering(&template).ok()?;
                if fields != args.len() {
                    return None;
                }
                let mut args = args.into_iter();
                for fragment in fragments {
                    match fragment {
                        Fragment::Literal(literal) => self.literal(&literal, pieces)?,
                        Fragment::Field => self.number(args.next()?, pieces, statements)?,
                    }
                }
                Some(())
            }
            _ => None,
        }
    }

    /// Neighbouring literals are one piece, and an empty one is none.
    fn literal(&mut self, literal: &str, pieces: &mut Vec<Piece>) -> Option<()> {
        self.literal_bytes += literal.len();
        if self.literal_bytes > MAX_LITERAL_BYTES {
            return None;
        }
        if literal.is_empty() {
            return Some(());
        }
        if let Some(Piece::Literal(last)) = pieces.last_mut() {
            last.push_str(literal);
        } else {
            pieces.push(Piece::Literal(literal.to_owned()));
        }
        Some(())
    }

    fn number(
        &mut self,
        mut value: ResolvedExpr,
        pieces: &mut Vec<Piece>,
        statements: &mut Vec<ResolvedStatement>,
    ) -> Option<()> {
        if value.ty != ResolvedType::I64 {
            return None;
        }
        self.scalar(&mut value)?;
        let id = ValueId::intrinsic_parameter(&format!("{}.printed", self.owner), self.numbers);
        self.numbers += 1;
        pieces.push(Piece::Number(id.clone()));
        let span = value.span;
        statements.push(ResolvedStatement::Let {
            task: false,
            binding: ResolvedBinding {
                id,
                name: "_printed".to_owned(),
                ownership: OwnershipMode::Value,
                ty: ResolvedType::I64,
                span,
            },
            mutable: false,
            value,
            span,
        });
        Some(())
    }
}

/// The stream and the text when `value` is what the compiler makes of a print:
/// a text, a view of it, the bytes of the view, and one write of them. In a loop
/// the bytes have a name of their own.
pub(crate) fn printed(value: &ResolvedExpr) -> Option<(bool, ResolvedExpr)> {
    let ResolvedExprKind::Block { statements, tail } = &value.kind else {
        return None;
    };
    let mut names = Vec::new();
    for statement in statements {
        let ResolvedStatement::Let {
            binding,
            mutable: false,
            value,
            ..
        } = statement
        else {
            return None;
        };
        names.push((binding, value));
    }
    let (stderr, written) = aggregate::text_output::stream(tail)?;
    let (owner, text, view, borrowed, bytes) = match names[..] {
        [(owner, text), (view, borrowed)] => (owner, text, view, borrowed, written),
        [(owner, text), (view, borrowed), (named, bytes)] => {
            let ResolvedExprKind::Place(place) = &written.kind else {
                return None;
            };
            if !place.projections.is_empty() || place.root != named.id {
                return None;
            }
            (owner, text, view, borrowed, bytes)
        }
        _ => return None,
    };
    let views = |expression: &ResolvedExpr, operation: &str, root: &ValueId| match &expression.kind
    {
        ResolvedExprKind::BorrowPlace {
            operation: found,
            place,
        } => found.as_str() == operation && place.projections.is_empty() && &place.root == root,
        _ => false,
    };
    (owner.ty == ResolvedType::String
        && views(borrowed, crate::byte_ops::STRING_AS_STR_ID, &owner.id)
        && views(bytes, crate::byte_ops::STR_AS_BYTES_ID, &view.id))
    .then(|| (stderr, text.clone()))
}

impl Prints {
    /// The signature of both imports.
    pub(super) fn signature() -> Signature {
        Signature {
            params: vec![I64, I32],
            results: vec![],
        }
    }

    /// Emit the marker of a print: its pieces, and zero for the byte count that
    /// nothing reads. `false` when `expression` is something else.
    pub(super) fn emit(
        &self,
        output: &mut impl ByteOutput,
        expression: &ResolvedExpr,
        value_indexes: &HashMap<ValueId, u32>,
    ) -> Result<bool, Diagnostic> {
        if !matches!(expression.kind, ResolvedExprKind::HostCommandCall(_)) {
            return Ok(false);
        }
        let print = self.prints.get(expression.id.as_str()).ok_or_else(|| {
            Diagnostic::io("SPX-W114", "a print has no pieces in the scalar lowering")
        })?;
        for piece in &print.pieces {
            match piece {
                Piece::Literal(literal) => {
                    for chunk in literal.as_bytes().chunks(8) {
                        let mut word = [0; 8];
                        word[..chunk.len()].copy_from_slice(chunk);
                        output.push(0x42); // i64.const
                        write_i64(output, i64::from_le_bytes(word));
                        let stream = if print.stderr { STDERR_WORD } else { 0 };
                        output.push(0x41); // i32.const
                        write_i32(output, stream + chunk.len() as i32);
                        call_import(output, LITERAL);
                    }
                }
                Piece::Number(id) => {
                    let index = value_indexes.get(id).ok_or_else(|| {
                        Diagnostic::io("SPX-W103", format!("unknown value identity `{id}`"))
                    })?;
                    local_get(output, *index);
                    output.push(0x41); // i32.const
                    write_i32(output, i32::from(print.stderr));
                    call_import(output, NUMBER);
                }
            }
        }
        output.push(0x42); // i64.const
        write_i64(output, 0);
        Ok(true)
    }
}

/// `(marker, addition)` pairs; each marker occurs once in a runtime that
/// [`printing_web`] extended. Such a module gathers no output in a memory.
const ADDITIONS: [(&str, &str); 2] = [
    (
        "  const programOutput = ",
        "  const texts = Object.freeze({ clearOutput() {}, takeOutput: () => new Uint8Array(0) });\n",
    ),
    (
        "    spx_format_step_v1: formatStep,\n",
        "    ...printCalls(programOutput, orNone),\n",
    ),
];

/// Add the two imports to the runtime of a package that prints.
pub(super) fn splice(runtime: &str) -> String {
    let mut text = runtime.to_owned();
    for (marker, addition) in ADDITIONS {
        assert_eq!(text.matches(marker).count(), 1, "Web runtime marker moved");
        text = text.replacen(marker, &format!("{addition}{marker}"), 1);
    }
    text.push('\n');
    text.push_str(RUNTIME);
    text
}
