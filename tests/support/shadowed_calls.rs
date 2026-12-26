//! Replacing `clipp` with `clip` would invoke `twice` (42) in place of
//! the declared function `demo.clip` (21). Both calls have the same type.
use semaprax::hir::{self, ResolvedExprKind};

pub fn sources() -> [String; 2] {
    [
        ("clip: fn(i64) -> i64", "", "twice"),
        ("", "let clip = twice; ", ""),
    ]
    .map(|(parameter, binding, argument)| {
        let source = format!(
            "module demo;\n\
             @id(\"demo.clip\") fn clip(n: i64) -> i64 {{ n }}\n\
             @id(\"demo.twice\") fn twice(n: i64) -> i64 {{ n + n }}\n\
             @id(\"demo.apply\") fn apply({parameter}) -> i64 {{ {binding}clipp(21) }}\n\
             @id(\"app.main\") fn main() -> i64 {{ apply({argument}) }}\n"
        );
        let candidate = source.replace("clipp(21)", "clip(21)");
        let program = semaprax::check(&candidate, "app.spx").unwrap();
        let resolved = hir::resolve(&program).unwrap();
        hir::validate(&resolved).unwrap();
        let apply = resolved
            .functions
            .iter()
            .find(|f| f.id.as_str() == "demo.apply")
            .unwrap();
        let mut call = &apply.body;
        while let ResolvedExprKind::Block { tail, .. } = &call.kind {
            call = tail;
        }
        assert!(
            matches!(&call.kind, ResolvedExprKind::Invoke { .. }),
            "{candidate}"
        );
        source
    })
}
