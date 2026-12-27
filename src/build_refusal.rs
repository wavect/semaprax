//! What a refused `build` calls the parts of a program: the names, the types
//! and the places of the source, and not those of the compiler.

use crate::ast::Span;
use crate::diagnostic::Diagnostic;
use crate::hir::{
    DeclarationId, OwnershipMode, ResolvedExpr, ResolvedExprKind, ResolvedFunction,
    ResolvedProgram, ResolvedType, ResolvedTypeDeclarationKind,
};

/// Deeper arguments of a type are left out: no reader needs them.
const TYPE_DEPTH: usize = 6;

/// `ty` as the source writes it.
pub(crate) fn type_text(program: &ResolvedProgram, ty: &ResolvedType) -> String {
    let mut text = String::new();
    write_type(program, ty, TYPE_DEPTH, &mut text);
    text
}

fn write_type(program: &ResolvedProgram, ty: &ResolvedType, depth: usize, text: &mut String) {
    if depth == 0 {
        text.push_str("..");
        return;
    }
    let list = |open: &str, types: &[ResolvedType], close: &str, text: &mut String| {
        text.push_str(open);
        for (index, ty) in types.iter().enumerate() {
            if index != 0 {
                text.push_str(", ");
            }
            write_type(program, ty, depth - 1, text);
        }
        text.push_str(close);
    };
    match ty {
        ResolvedType::Never => text.push_str("no value"),
        ResolvedType::OnceFunction => text.push_str("FnOnce() -> i64"),
        ResolvedType::OnceFunctionI64 => text.push_str("FnOnceI64() -> i64"),
        ResolvedType::OnceFunctionI64Pair => text.push_str("FnOnceI64Pair() -> i64"),
        ResolvedType::MutFunctionI64 => text.push_str("FnMutI64(i64) -> i64"),
        ResolvedType::Function { parameters, result } => {
            list("fn(", parameters, ") -> ", text);
            write_type(program, result, depth - 1, text);
        }
        ResolvedType::Unit => text.push_str("()"),
        ResolvedType::I64 => text.push_str("i64"),
        ResolvedType::I32 => text.push_str("i32"),
        ResolvedType::U32 => text.push_str("u32"),
        ResolvedType::Char => text.push_str("char"),
        ResolvedType::U8 => text.push_str("u8"),
        ResolvedType::Usize => text.push_str("usize"),
        ResolvedType::ArrayU8(length) => text.push_str(&format!("[u8; {length}]")),
        ResolvedType::F32 => text.push_str("f32"),
        ResolvedType::F64 => text.push_str("f64"),
        ResolvedType::Bool => text.push_str("bool"),
        ResolvedType::String => text.push_str("string"),
        ResolvedType::Bytes => text.push_str("Bytes"),
        ResolvedType::Str => text.push_str("str"),
        ResolvedType::SliceU8 => text.push_str("Slice<u8>"),
        ResolvedType::StringMap => text.push_str("Map<string, i64>"),
        ResolvedType::TypeParameter { .. } => text.push_str("a type parameter"),
        ResolvedType::Nominal {
            declaration,
            arguments,
        } => {
            text.push_str(name(program, declaration));
            if !arguments.is_empty() {
                list("<", arguments, ">", text);
            }
        }
    }
}

/// The source name of a declaration or a built-in function.
pub(crate) fn name<'a>(program: &'a ResolvedProgram, id: &'a DeclarationId) -> &'a str {
    if let Some(declaration) = program.declarations.declaration(id) {
        return &declaration.name;
    }
    let text = id.as_str();
    match text {
        crate::map_ops::MAP_ID => return "Map",
        crate::list_ops::LIST_ID => return "List",
        _ => {}
    }
    crate::string_ops::by_id(text)
        .map(|op| op.name())
        .or_else(|| crate::str_ops::by_id(text).map(|op| op.name()))
        .or_else(|| crate::byte_ops::by_id(text).map(|op| op.name()))
        .or_else(|| crate::vec_ops::by_id(text).map(|op| op.name()))
        .or_else(|| crate::map_ops::by_id(text).map(|op| op.name()))
        .or_else(|| crate::list_ops::by_id(text).map(|op| op.name()))
        .or_else(|| crate::box_ops::by_id(text).map(|op| op.name()))
        .or_else(|| crate::iterator_ops::by_id(text).map(|op| op.name()))
        .or_else(|| crate::host_io_ops::by_id(text).map(|op| op.name()))
        .unwrap_or(text)
}

/// `x: own Vec<Note>`.
pub(crate) fn parameter_text(
    program: &ResolvedProgram,
    name: &str,
    ownership: OwnershipMode,
    ty: &ResolvedType,
) -> String {
    let mode = match ownership {
        OwnershipMode::Value => "",
        OwnershipMode::Own => "own ",
        OwnershipMode::Borrow => "borrow ",
        OwnershipMode::Shared => "",
    };
    format!("{name}: {mode}{}", type_text(program, ty))
}

/// What the source shows where `expression` stands.
pub(crate) fn form(program: &ResolvedProgram, expression: &ResolvedExpr) -> String {
    let fixed = match &expression.kind {
        ResolvedExprKind::Call { callee, .. } => {
            return format!("a call of `{}`", name(program, callee));
        }
        ResolvedExprKind::HostCommandCall(call) => {
            return format!(
                "a call of `{}`",
                crate::command_io_ops::name(call.operation)
            );
        }
        ResolvedExprKind::BorrowPlace { operation, .. }
        | ResolvedExprKind::ByteRange { operation, .. } => {
            return format!("a call of `{}`", name(program, operation));
        }
        ResolvedExprKind::NativeRustImportCall(call) => {
            return format!(
                "a call of the Rust import `{}`",
                import(program, &call.import)
            );
        }
        ResolvedExprKind::Match { scrutinee, .. } => {
            return format!("a `match` on a `{}`", type_text(program, &scrutinee.ty));
        }
        ResolvedExprKind::ConstructRecord { record, .. } => {
            return format!("a value of record `{}`", name(program, record));
        }
        ResolvedExprKind::ConstructVariant { variant, case, .. } => {
            return format!(
                "a value of `{}` case `{}`",
                name(program, variant),
                name(program, case)
            );
        }
        ResolvedExprKind::Binary { left, .. } => {
            return format!(
                "an operator on values of type `{}`",
                type_text(program, &left.ty)
            );
        }
        ResolvedExprKind::VecConstructor { .. } => "a list literal `[..]`",
        ResolvedExprKind::ArrayU8(_) | ResolvedExprKind::RepeatArrayU8 { .. } => "a byte array",
        ResolvedExprKind::LexicalExit { .. } => "a `return`, `break` or `continue`",
        ResolvedExprKind::Closure { .. } => "a closure",
        ResolvedExprKind::FunctionReference { .. } => "a function used as a value",
        ResolvedExprKind::Invoke { .. } => "a call of a function value",
        ResolvedExprKind::BorrowedUtf8Literal(_) => "a text that stays a `str`",
        ResolvedExprKind::LiteralFormat { .. } => "a `format(..)`",
        ResolvedExprKind::VecFieldRead { .. } | ResolvedExprKind::RowLoan { .. } => {
            "a read of a list element in place"
        }
        ResolvedExprKind::Place(place) if !place.projections.is_empty() => "a field read",
        ResolvedExprKind::Project { .. } => "a field read",
        ResolvedExprKind::Try { .. } | ResolvedExprKind::TryOption { .. } => "a `?`",
        ResolvedExprKind::UpdateRecord { .. } => "a record update",
        ResolvedExprKind::Upcast { .. } => "a use of a class as its base class",
        ResolvedExprKind::Yield { .. } => "a `yield`",
        ResolvedExprKind::Block { .. } => "a block",
        ResolvedExprKind::If { .. } => "an `if`",
        _ => return format!("a `{}` value", type_text(program, &expression.ty)),
    };
    fixed.to_owned()
}

fn import<'a>(program: &'a ResolvedProgram, id: &'a DeclarationId) -> &'a str {
    program
        .interfaces
        .iter()
        .flat_map(|interface| &interface.imports)
        .find(|import| import.id == *id)
        .map_or(id.as_str(), |import| import.name.as_str())
}

/// No native or Web build links a Rust import.
pub(crate) fn refuse_rust_imports(
    program: &ResolvedProgram,
    code: &'static str,
    target: &str,
) -> Result<(), Diagnostic> {
    program
        .interfaces
        .iter()
        .flat_map(|interface| &interface.imports)
        .find(|import| import.native_rust)
        .map_or(Ok(()), |import| {
            Err(no_rust_import(
                code,
                target,
                &format!("`{}`", import.name),
                import.span,
            ))
        })
}

/// [`refuse_rust_imports`] before the names of the program are resolved.
pub(crate) fn refuse_parsed_rust_imports(
    program: &crate::ast::Program,
    code: &'static str,
    target: &str,
) -> Result<(), Diagnostic> {
    program
        .interfaces
        .iter()
        .flat_map(|interface| &interface.imports)
        .find(|import| import.native_rust)
        .map_or(Ok(()), |import| {
            Err(no_rust_import(
                code,
                target,
                &format!("`{}`", import.name),
                import.span,
            ))
        })
}

/// `subject` uses Rust code, and `target` has no Rust side to link it with.
pub(crate) fn no_rust_import(
    code: &'static str,
    target: &str,
    subject: &str,
    span: Span,
) -> Diagnostic {
    Diagnostic::io(
        code,
        format!("{subject} is a Rust import, and a {target} build cannot link Rust code"),
    )
    .with_help(
        "the Rust interop bundle links it (docs/NATIVE-RUST-INTEROP-V1.md); for this target \
         `main` and the exported functions must not reach it",
    )
    .placed(span)
}

/// `program` declares a resource, which a `target` build does not take.
pub(crate) fn no_resource(
    code: &'static str,
    target: &str,
    program: &ResolvedProgram,
) -> Diagnostic {
    let resource = program
        .types
        .iter()
        .find(|item| matches!(item.kind, ResolvedTypeDeclarationKind::Resource { .. }));
    match resource {
        Some(resource) => Diagnostic::io(
            code,
            format!("resource `{}` cannot be in a {target} build", resource.name),
        )
        .placed(resource.span),
        None => Diagnostic::io(code, format!("a resource cannot be in a {target} build")),
    }
}

/// A native build without the runtime that reads standard input in parts.
pub(crate) fn no_stdin_reader(program: &ResolvedProgram) -> Diagnostic {
    let reader = crate::stdin_stream_ops::is_reader;
    let refusal = Diagnostic::io(
        "SPX-B103",
        "this native build has no runtime for a `StdinReader`",
    )
    .with_help(
        "read standard input whole with `stdin_read`, or build a Project with the profile \
         `language-command-io.stream.v2`; `semaprax run` executes the file as long as `main` \
         opens no reader",
    );
    let user = program.functions.iter().find(|function| {
        reader(&function.return_type)
            || function
                .params
                .iter()
                .any(|parameter| reader(&parameter.ty))
            || find(function, &|expression| reader(&expression.ty)).is_some()
    });
    match user {
        Some(function) => refusal.placed(function.span),
        None => refusal,
    }
}

/// A `yield` at `span` for a target without a way to suspend a function.
pub(crate) fn no_yield(code: &'static str, target: &str, span: Span) -> Diagnostic {
    Diagnostic::io(
        code,
        format!("a {target} build cannot compile `yield`: it cannot suspend a function"),
    )
    .with_help(
        "`main` or an exported function calls it, and only a host can drive a function with \
         `yields`, through `interpreter::resumable` (docs/RESUMABLE-EFFECTS-V1.md); a function \
         that neither reaches is left out",
    )
    .placed(span)
}

/// A text literal that stays a `str`, in a module of `--export` functions.
pub(crate) fn no_fixed_text(program: &ResolvedProgram) -> Diagnostic {
    let refusal = Diagnostic::io(
        "SPX-W119",
        "a web export has no place for a text literal that stays a `str`",
    )
    .with_help(
        "bind it as a `string`, borrow it with `string_as_str` and build with `--profile \
         text-toolkit-v1`; a program built from `main`, without `--export`, may keep it",
    );
    let mut functions = program.functions.iter().chain(
        program
            .function_instances
            .iter()
            .map(|instance| &instance.function),
    );
    match functions.find_map(|function| {
        find(function, &|expression| {
            matches!(expression.kind, ResolvedExprKind::BorrowedUtf8Literal(_))
        })
    }) {
        Some(literal) => refusal.placed(literal.span),
        None => refusal,
    }
}

/// Say in the terms of the source what an emitter refuses that knows only its
/// own state: the innermost expression it was at, `function` and `build`.
pub(crate) fn emitted(
    refusal: Diagnostic,
    build: &str,
    program: &ResolvedProgram,
    function: &ResolvedFunction,
) -> Diagnostic {
    let mut refusal = refusal.placed(function.span);
    if !matches!(refusal.code, "SPX-W110" | "SPX-W130" | "SPX-B103") {
        return refusal;
    }
    if refusal.help.is_none() {
        refusal.help = Some(
            "`semaprax check` accepts it and `semaprax run` executes it; for a build, use \
             another target or write this part in another way"
                .to_owned(),
        );
    } else if refusal.code != "SPX-W110" {
        return refusal;
    }
    let part = refusal
        .span
        .and_then(|span| find(function, &|expression| expression.span == span))
        .map_or_else(
            || "a part".to_owned(),
            |expression| form(program, expression),
        );
    refusal.message = format!(
        "{build} cannot compile {part} in function `{}` yet: {}",
        function.name, refusal.message
    )
    .into();
    refusal
}

/// The first expression of `function` that `wanted` accepts.
pub(crate) fn find<'a>(
    function: &'a ResolvedFunction,
    wanted: &dyn Fn(&ResolvedExpr) -> bool,
) -> Option<&'a ResolvedExpr> {
    let mut pending = function
        .ensures
        .iter()
        .rev()
        .chain(std::iter::once(&function.body))
        .chain(function.requires.iter().rev())
        .collect::<Vec<_>>();
    while let Some(expression) = pending.pop() {
        if wanted(expression) {
            return Some(expression);
        }
        crate::hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    None
}
