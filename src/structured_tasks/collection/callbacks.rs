//! Checked pure callbacks behind the ordered map and the serial left fold.
//!
//! Admission selects two explicit stable IDs of the exact shapes
//! `fn(own Bytes) -> i64` and `fn(i64, i64) -> i64`, requires each whole
//! dispatch closure to be free of effects and suspensions, and retains the
//! interpreter's dispatch index. Calls share only immutable checked HIR, so
//! workers may overlap them. Each call owns its input and settles it on return.

use super::super::checked;

use super::Failure;
use crate::diagnostic::Diagnostic;
use crate::hir::{OwnershipMode, ResolvedFunction, ResolvedProgram, ResolvedType};
use crate::interpreter::retained_call::{
    prepare_retained_call, PreparedRetainedCall, RetainedValue,
};

/// One callback role: its admitted parameters and the help naming its shape.
struct Shape {
    role: &'static str,
    signature: &'static str,
    params: &'static [(OwnershipMode, ResolvedType)],
    help: &'static str,
}

const MAP: Shape = Shape {
    role: "map",
    signature: "fn(own Bytes) -> i64",
    params: &[(OwnershipMode::Own, ResolvedType::Bytes)],
    help: "declare an effect-free `fn map(item: own Bytes) -> i64` with an explicit `@id`",
};

const FOLD: Shape = Shape {
    role: "fold",
    signature: "fn(i64, i64) -> i64",
    params: &[
        (OwnershipMode::Value, ResolvedType::I64),
        (OwnershipMode::Value, ResolvedType::I64),
    ],
    help: "declare an effect-free `fn fold(total: i64, item: i64) -> i64` with an explicit `@id`",
};

pub(super) struct Callbacks<'a> {
    program: &'a ResolvedProgram,
    map: PreparedRetainedCall,
    fold: PreparedRetainedCall,
}

impl<'a> Callbacks<'a> {
    pub(super) fn prepare(
        program: &'a ResolvedProgram,
        map_id: &str,
        fold_id: &str,
    ) -> Result<Self, Vec<Diagnostic>> {
        Ok(Self {
            program,
            map: admit(program, map_id, &MAP)?,
            fold: admit(program, fold_id, &FOLD)?,
        })
    }

    pub(super) fn map(&self, input: Vec<u8>, max_steps: usize) -> Result<i64, Failure> {
        self.call(&self.map, &[RetainedValue::Bytes(input)], max_steps)
    }

    pub(super) fn fold(&self, acc: i64, item: i64, max_steps: usize) -> Result<i64, Failure> {
        let arguments = [RetainedValue::I64(acc), RetainedValue::I64(item)];
        self.call(&self.fold, &arguments, max_steps)
    }

    fn call(
        &self,
        prepared: &PreparedRetainedCall,
        arguments: &[RetainedValue],
        max_steps: usize,
    ) -> Result<i64, Failure> {
        match checked::call(self.program, prepared, arguments, max_steps)? {
            RetainedValue::I64(value) => Ok(value),
            _ => Err(Failure::Rejected),
        }
    }
}

fn admit(
    program: &ResolvedProgram,
    id: &str,
    shape: &Shape,
) -> Result<PreparedRetainedCall, Vec<Diagnostic>> {
    let role = shape.role;
    if let Some(function) = program.functions.iter().find(|item| item.id.as_str() == id) {
        if !signature_is_admitted(function, shape) {
            let message = format!(
                "collection {role} callback `{id}` must be a pure `{}`",
                shape.signature
            );
            return Err(collection_refusal(function, message, shape));
        }
    }
    // HIR validity, a missing or automatic identity, and body admission,
    // including import refusal, are owned by the retained-call seam and keep
    // its diagnostics.
    let prepared = prepare_retained_call(program, id)?;
    if !checked::closure_is_pure(program, &prepared) {
        return Err(vec![Diagnostic::io(
            "SPX-H010",
            format!("collection {role} callback `{id}` reaches an effect or suspension"),
        )
        .with_help(shape.help)]);
    }
    Ok(prepared)
}

fn signature_is_admitted(function: &ResolvedFunction, shape: &Shape) -> bool {
    is_pure(function)
        && function.return_type == ResolvedType::I64
        && function.params.len() == shape.params.len()
        && function
            .params
            .iter()
            .zip(shape.params)
            .all(|(parameter, (ownership, ty))| {
                parameter.ownership == *ownership && parameter.ty == *ty
            })
}

fn is_pure(function: &ResolvedFunction) -> bool {
    function.effects.is_empty() && function.yields.is_none()
}

fn collection_refusal(
    function: &ResolvedFunction,
    message: String,
    shape: &Shape,
) -> Vec<Diagnostic> {
    vec![Diagnostic::error("SPX-H010", message, function.span).with_help(shape.help)]
}
