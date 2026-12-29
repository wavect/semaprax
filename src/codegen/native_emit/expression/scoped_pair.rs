//! Recheck the resolved targets. A record name or a parser decision alone
//! never authorizes a worker, including when a caller supplies raw HIR.
use super::super::*;
use crate::hir::ResolvedFieldInitializer;

pub(in crate::codegen::native_emit) fn available(profile: NativeOutputProfile) -> bool {
    matches!(
        profile,
        NativeOutputProfile::Legacy
            | NativeOutputProfile::SourceCommand
            | NativeOutputProfile::StdoutTranscript
    )
}

fn scalar(root: &ResolvedExpr) -> bool {
    use ResolvedExprKind as E;
    let mut pending = vec![root];
    while let Some(expr) = pending.pop() {
        if !matches!(expr.ty, ResolvedType::I64 | ResolvedType::Bool) {
            return false;
        }
        match &expr.kind {
            E::Int(_) | E::Bool(_) => {}
            E::Place(place) if place.projections.is_empty() => {}
            E::Unary { value, .. } => pending.push(value),
            E::Binary { left, right, .. } => {
                pending.push(right);
                pending.push(left);
            }
            E::Block { statements, tail } if statements.is_empty() => pending.push(tail),
            E::If {
                condition,
                then_branch,
                else_branch,
            } => {
                pending.push(else_branch);
                pending.push(then_branch);
                pending.push(condition);
            }
            _ => return false,
        }
    }
    true
}

impl<O: COutput> CEmitter<'_, O> {
    fn pair_child<'e>(&self, expr: &'e ResolvedExpr) -> Option<(String, &'e ResolvedExpr)> {
        let ResolvedExprKind::Call {
            callee,
            instance: None,
            type_arguments,
            args,
        } = &expr.kind
        else {
            return None;
        };
        let [arg] = args.as_slice() else { return None };
        let f = self.program.functions.iter().find(|f| f.id == *callee)?;
        let [param] = f.params.as_slice() else {
            return None;
        };
        if !type_arguments.is_empty()
            || param.ownership != hir::OwnershipMode::Value
            || param.ty != ResolvedType::I64
            || f.return_type != ResolvedType::I64
            || !f.effects.is_empty()
            || f.yields.is_some()
            || !matches!(
                arg.kind,
                ResolvedExprKind::Int(_) | ResolvedExprKind::Place(_)
            )
            || !scalar(arg)
            || !scalar(&f.body)
            || !f.requires.iter().chain(&f.ensures).all(scalar)
        {
            return None;
        }
        let target = self
            .functions
            .get(&FunctionExecutionId::Monomorphic(callee.clone()))?;
        Some((target.symbol.clone(), arg))
    }

    pub(super) fn emit_pair(
        &mut self,
        record: &DeclarationId,
        fields: &[ResolvedFieldInitializer],
        destination: &str,
    ) -> Result<bool, Diagnostic> {
        if !available(self.output_profile)
            || self.bytes_plan.is_some()
            || self.semantic_metered
            || !record.as_str().ends_with(".scoped_pair")
            || !self
                .program
                .types
                .iter()
                .any(|t| t.id == *record && t.name == crate::ast::SCOPED_PAIR)
        {
            return Ok(false);
        }
        let [left, right] = fields else {
            return Ok(false);
        };
        if left.field.as_str() != format!("{record}.left")
            || right.field.as_str() != format!("{record}.right")
        {
            return Ok(false);
        }
        let (Some((first, x)), Some((second, y))) =
            (self.pair_child(&left.value), self.pair_child(&right.value))
        else {
            return Ok(false);
        };
        let x = self.emit_expr(x)?;
        let y = self.emit_expr(y)?;
        let a = self.temporary(&ResolvedType::I64)?;
        let b = self.temporary(&ResolvedType::I64)?;
        let failed_right = self.temporary(&ResolvedType::Bool)?;
        self.line(&format!("spx_status = spx_scoped_pair(spx_ctx, {first}, {}, {second}, {}, &{a}, &{b}, &{failed_right});", x.code, y.code));
        self.line(&format!("if ({failed_right}) {{"));
        self.indent += 1;
        self.emit_operation_failure_check_at(&right.value.id)?;
        self.indent -= 1;
        self.line("} else {");
        self.indent += 1;
        self.emit_operation_failure_check_at(&left.value.id)?;
        self.indent -= 1;
        self.line("}");
        self.line(&format!(
            "{destination}.{} = {a};",
            c_field_symbol(&left.field)
        ));
        self.line(&format!(
            "{destination}.{} = {b};",
            c_field_symbol(&right.field)
        ));
        Ok(true)
    }
}

pub(in crate::codegen::native_emit) fn emit_runtime(output: &mut impl COutput, reuse: bool) {
    output.push_str(WORKER);
    if reuse {
        output.push_str("#ifndef SPX_NO_ENTRY_WRAPPER\n");
        output.push_str(include_str!("pair_scope.c"));
        output.push_str("#endif\n");
    }
    output.push_str(DISPATCH);
}

pub(in crate::codegen::native_emit) const OPEN: &str = r#"#ifdef SPX_PAIR_SCOPE
struct spx_pair_scope spx_scope = { .context = &spx_ctx };
struct spx_pair_scope *spx_previous = spx_pair_owner;
spx_pair_owner = &spx_scope;
#endif
"#;

pub(in crate::codegen::native_emit) const CLOSE: &str = r#"#ifdef SPX_PAIR_SCOPE
spx_pair_close(&spx_scope);
spx_pair_owner = spx_previous;
#endif
"#;

const WORKER: &str = r#"
typedef spx_status_token (*spx_pair_fn)(struct spx_context *, int64_t, int64_t *);
#if defined(SPX_SCOPED_WORKER) && (defined(__unix__) || defined(__APPLE__)) && !defined(_WIN32)
#include <pthread.h>
struct spx_pair_job {
    spx_pair_fn call;
    int64_t input, result;
    uint32_t depth;
    uint64_t nonce;
    struct spx_status_entry entry;
    spx_status_token status;
};

static void *spx_pair_worker(void *arg) {
    struct spx_pair_job *job = arg;
    struct spx_context child = {0};
    if (!spx_context_init(&child, job->nonce, &job->entry, 1, NULL, NULL, NULL))
        spx_runtime_invariant_failure("scoped worker initialization");
    child.call_depth = job->depth;
    job->status = job->call(&child, job->input, &job->result);
    return NULL;
}
"#;

const DISPATCH: &str = r#"#endif

static __attribute__((unused)) spx_status_token spx_scoped_pair(
    struct spx_context *ctx, spx_pair_fn first, int64_t x, spx_pair_fn second, int64_t y,
    int64_t *a, int64_t *b, bool *failed_right
) {
    *failed_right = false;
#if defined(SPX_SCOPED_WORKER) && (defined(__unix__) || defined(__APPLE__)) && !defined(_WIN32)
    if (ctx->trace == NULL && sizeof(struct spx_context) <= 16384) {
        struct spx_pair_job job = {
            .call = second, .input = y, .depth = ctx->call_depth, .nonce = ctx->invocation_nonce
        };
        pthread_t worker;
        bool started;
#ifdef SPX_PAIR_SCOPE
        /* The first split keeps the one-shot path. Only a second eligible
           split starts a reusable worker, scoped to this exact entry. */
        struct spx_pair_scope *scope = spx_pair_owner;
        bool bound = scope && scope->context == ctx;
        bool reuse = bound && scope->seen;
        if (bound) scope->seen = true;
        if (reuse) started = spx_pair_send(scope, &job);
        else
#endif
        started = pthread_create(&worker, NULL, spx_pair_worker, &job) == 0;
        if (started) {
            spx_status_token status = first(ctx, x, a);
            /* A left failure cannot release the right call's stack slot. */
#ifdef SPX_PAIR_SCOPE
            if (reuse) spx_pair_drain(scope);
            else
#endif
            if (pthread_join(worker, NULL) != 0)
                spx_runtime_invariant_failure("scoped worker join");
            if (status != SPX_STATUS_SUCCESS) return status;
            if (job.status != SPX_STATUS_SUCCESS) {
                *failed_right = true;
                /* Re-home the domain bytes and the optional scalar diagnostic.
                   The two arenas' tokens are never interchangeable. */
                if (job.status != 1 || !spx_status_arena_push(ctx, job.entry.status, &status) ||
                    (job.entry.detail_attached && !spx_status_attach_detail(ctx, status, job.entry.detail)))
                    spx_runtime_invariant_failure("scoped worker status");
                return status;
            }
            *b = job.result;
            return SPX_STATUS_SUCCESS;
        }
    }
#endif
    spx_status_token status = first(ctx, x, a);
    if (status != SPX_STATUS_SUCCESS) return status;
    *failed_right = true;
    return second(ctx, y, b);
}

"#;
