//! Closures that capture a runtime-selected callable with its environment.
use semaprax::hir::{self, ResolvedExprKind, ResolvedStatement, ResolvedType};
use semaprax::interpreter::{self, InterpreterOptions};
use std::process::Command;

/// `main` is 141 + 109 + 28 + 13 + 42 = 333.
const SOURCE: &str = r#"
module test.composed_closures;
@id("cc.inc") fn inc(x:i64)->i64 { x + 1 }
@id("cc.dec") fn dec(x:i64)->i64 { x - 1 }
@id("cc.pick") fn pick(up:bool)->fn(i64)->i64 { if up { inc } else { dec } }
@id("cc.branch") fn branch(up:bool, x:i64)->i64 {
    let op = pick(up);
    let mut offset = 100;
    let composed = fn(v:i64)->i64 { op(v) + offset };
    offset = 0;
    composed(x) + offset
}
@id("cc.scaled") fn scaled(factor:i64, bias:i64)->fn(i64)->i64 {
    fn(v:i64)->i64 { v * factor + bias }
}
@id("cc.compose") fn compose(op:fn(i64)->i64, offset:i64)->fn(i64)->i64 {
    fn(v:i64)->i64 { op(v) + offset }
}
@id("cc.nested") fn nested()->i64 {
    let mut factor = 3;
    let made = compose(scaled(factor, 2), 5);
    factor = 50;
    let copied = made;
    copied(7)
}
@id("cc.full") fn full()->i64 {
    let a=1; let b=1; let c=1; let d=1; let e=1; let f=1; let g=1;
    let inner = fn(v:i64)->i64 { v+a+b+c+d+e+f+g };
    let outer = fn(v:i64)->i64 { inner(v) };
    outer(6)
}
@id("cc.order") fn order()->i64 {
    let op = pick(true);
    let mut seen = 1;
    let composed = fn(a:i64, b:i64)->i64 { op(a) * 10 + op(b) };
    composed(seen, { seen = 20; seen + 1 })
}
@id("app.main") fn main()->i64 {
    branch(true, 40) + branch(false, 10) + nested() + full() + order()
}
"#;

const FAILING: &str = r#"
module test.composed_failure;
@id("cc.divide") fn divide(n:i64)->fn(i64)->i64 { fn(v:i64)->i64 { n / v } }
@id("cc.compose") fn compose(op:fn(i64)->i64, offset:i64)->fn(i64)->i64 {
    fn(v:i64)->i64 { op(v) + offset }
}
@id("app.main") fn main()->i64 { let f = compose(divide(42), 1); f(0) }
"#;

fn outcome(source: &str) -> String {
    let fixture = crate::temp_dir::TempDir::new("composed-closure");
    let path = fixture.join("source.spx");
    let (program, _) = super::checked(source);
    std::fs::write(&path, semaprax::format::canonical(&program)).unwrap();
    interpreter::interpret(&path, "app.main", &[], &InterpreterOptions::default())
        .unwrap()
        .envelope
}

fn node(program: &semaprax::ast::Program, probe: &str) {
    let available = Command::new("node").arg("--version").output().is_ok();
    assert!(available || std::env::var_os("SPX_REQUIRE_NODE").is_none());
    if !available {
        return;
    }
    let fixture = crate::temp_dir::TempDir::new("composed-closure-web");
    let root = fixture.join("web");
    semaprax::wasm::build_web(program, &root).unwrap();
    std::fs::write(root.join("package.json"), "{\"type\":\"module\"}\n").unwrap();
    std::fs::write(
        root.join("probe.mjs"),
        format!(
            "import {{readFile}} from 'node:fs/promises';\nimport {{instantiateBytes}} from './semaprax.js';\nconst {{instance}}=await instantiateBytes(await readFile('./app.wasm'));\n{probe}\n"
        ),
    )
    .unwrap();
    let output = Command::new("node")
        .arg("probe.mjs")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn native(program: &semaprax::ast::Program, check: &str) {
    let available = Command::new("clang").arg("--version").output().is_ok();
    assert!(available || std::env::var_os("SPX_REQUIRE_CLANG").is_none());
    if !available {
        return;
    }
    let generated = semaprax::codegen::emit_c(program).unwrap();
    let probe = format!(
        r#"
int main(void) {{
 struct spx_status_entry entries[UINT32_C(16)]; struct spx_context context={{0}};
 if(!spx_context_init(&context,UINT64_C(91),entries,UINT32_C(16),NULL,NULL,NULL)) return 1;
 for(unsigned run=0;run<3;run++){{int64_t value=INT64_C(-1); spx_status_token status=spx_decl_6170702e6d61696e(&context,&value); if({check}) return 2;}} return 0;
}}
"#
    );
    crate::native_probe::run_native_probe(&generated, &probe, "composed closure");
}

#[test]
fn composed_closures_keep_target_and_environment_on_every_backend() {
    let (program, _) = super::checked(SOURCE);
    // order() evaluates op(1)*10 + op(21).
    for _ in 0..2 {
        let envelope = outcome(SOURCE);
        assert!(envelope.contains("\"value\":\"333\""), "{envelope}");
    }
    native(
        &program,
        "status!=SPX_STATUS_SUCCESS || value!=INT64_C(333)",
    );
    node(
        &program,
        "for(let run=0;run<3;run++) if(instance.exports.semaprax_main()!==333n) throw Error('composed result changed');",
    );
}

#[test]
fn composed_closures_propagate_a_checked_failure_of_the_inner_body() {
    let (program, _) = super::checked(FAILING);
    let envelope = outcome(FAILING);
    assert!(
        envelope.contains("\"outcome\":") && !envelope.contains("\"kind\":\"returned\""),
        "{envelope}"
    );
    native(&program, "status==SPX_STATUS_SUCCESS || value!=INT64_C(-1)");
    node(
        &program,
        "for(let run=0;run<3;run++){let failed=false; try{instance.exports.semaprax_main()}catch{failed=true} if(!failed) throw Error('failure was lost');}",
    );
}

#[test]
fn composed_closures_graph_names_exact_targets_and_rejects_forgery() {
    let (program, resolved) = super::checked(SOURCE);
    let graph = semaprax::graph::to_json(&program).unwrap();
    semaprax::graph::verify_json(&program, &graph).unwrap();
    // The branch composition can enter both named functions and nothing else.
    let exact = "\"candidate_targets\":[\"cc.dec\",\"cc.inc\"]";
    assert!(graph.contains(exact), "{graph}");
    let forged = graph.replacen(exact, "\"candidate_targets\":[\"cc.inc\"]", 1);
    assert!(semaprax::graph::verify_json(&program, &forged).is_err());

    let mut forged = resolved;
    let compose = forged
        .functions
        .iter_mut()
        .find(|function| function.id.as_str() == "cc.compose")
        .unwrap();
    let mut site = &mut compose.body;
    let captures = loop {
        match &mut site.kind {
            ResolvedExprKind::Block { tail, .. } => site = tail,
            ResolvedExprKind::Closure { captures, .. } => break captures,
            _ => panic!("expected the composed closure"),
        }
    };
    let capture = captures
        .iter_mut()
        .find(|capture| matches!(capture.binding.ty, ResolvedType::Function { .. }))
        .unwrap();
    capture.binding.ty = ResolvedType::Function {
        parameters: vec![ResolvedType::Bool],
        result: Box::new(ResolvedType::I64),
    };
    assert!(hir::validate(&forged).is_err());
}

#[test]
fn composed_closures_leave_scalar_captures_as_they_were() {
    let (_, resolved) = super::checked(SOURCE);
    let full = resolved
        .functions
        .iter()
        .find(|function| function.id.as_str() == "cc.full")
        .unwrap();
    let ResolvedExprKind::Block { statements, .. } = &full.body.kind else {
        panic!("expected a block");
    };
    let counts = statements
        .iter()
        .filter_map(|statement| match statement {
            ResolvedStatement::Let { value, .. } => match &value.kind {
                ResolvedExprKind::Closure { captures, .. } => Some(captures.len()),
                _ => None,
            },
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(counts, [7, 1]);
}

#[test]
fn composed_closures_reject_environments_cycles_and_escapes_before_execution() {
    // One scalar more than `full` needs nine cells.
    let wide = SOURCE
        .replace("let inner = fn", "let h=1; let inner = fn")
        .replace("v+a+b+c+d+e+f+g }", "v+a+b+c+d+e+f+g+h }");
    // Each call wraps its own argument, so the environment has no bound.
    let growing = r#"
module test.composed_growing;
@id("cc.inc") fn inc(x:i64)->i64 { x + 1 }
@id("cc.grow") fn grow(op:fn(i64)->i64, n:i64)->i64 {
    let next = fn(v:i64)->i64 { op(v) + 1 };
    if n <= 0 { next(0) } else { grow(next, n - 1) }
}
@id("app.main") fn main()->i64 { grow(inc, 3) }
"#;
    for source in [wide.as_str(), growing] {
        let errors = match semaprax::check(source, "composed.spx") {
            Ok(program) => hir::resolve(&program)
                .and_then(|resolved| hir::validate(&resolved).map_err(|error| vec![error]))
                .unwrap_err(),
            Err(errors) => errors,
        };
        assert!(
            errors.iter().any(|error| error.code == "SPX-H006"),
            "{errors:?}"
        );
    }
    // Two callables, a callable used as a value, and a nested closure.
    for body in [
        "let f = fn(v:i64)->i64 { a(v) + b(v) }; f(1)",
        "let f = fn(v:i64)->i64 { let g = a; g(v) }; f(1)",
        "let f = fn(v:i64)->i64 { let g = fn(w:i64)->i64 { a(w) }; g(v) }; f(1)",
    ] {
        let source = format!(
            "module test.composed_escape;\n@id(\"cc.inc\") fn inc(x:i64)->i64 {{ x + 1 }}\n@id(\"cc.bad\") fn bad(a:fn(i64)->i64, b:fn(i64)->i64)->i64 {{ {body} }}\n@id(\"app.main\") fn main()->i64 {{ bad(inc, inc) }}\n"
        );
        let errors = semaprax::check(&source, "composed.spx").unwrap_err();
        assert!(
            errors.iter().any(|error| error.code == "SPX-T288"),
            "{errors:?}"
        );
    }
}

#[test]
fn composed_callable_requires_authenticated_targets() {
    let source = r#"module test.missing_target;
@id("cc.unused") fn unused(op:fn(i64)->i64)->fn(i64)->i64 {
    fn(v:i64)->i64 { op(v) }
}
@id("app.main") fn main()->i64 { 0 }
"#;
    let parsed = semaprax::parse(source, "missing-target.spx").unwrap();
    let errors = hir::resolve(&parsed).unwrap_err();
    assert!(
        errors.iter().any(|error| error.code == "SPX-H006"),
        "{errors:?}"
    );
}

#[test]
fn composed_native_callable_entries_use_c_object_representation() {
    let (program, _) = super::checked(SOURCE);
    let generated = semaprax::codegen::emit_c(&program).unwrap();
    assert!(generated.contains("_pack_entry("));
    assert!(generated.contains("_unpack_entry("));
    assert!(generated.contains("callable pointer exceeds one closure cell"));
    assert!(!generated.contains("(uint64_t)(uintptr_t)spx_tmp"));
}
