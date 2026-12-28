use super::{collect_expected_edges, collect_expected_edges_impl};
use std::collections::BTreeMap;

#[test]
fn type_only_import_edges_match_the_original_call_walk_with_nested_local_calls() {
    let provider = r#"module provider;
@id("provider.record") record Record { @id("provider.record.n") n:i64, }
@id("provider.read") fn read(n:i64)->i64 {n}
"#;
    let consumer = r#"module consumer;
use type @id("provider.record") from provider as Imported;
@id("consumer.local") fn local(n:i64)->i64 {n+1}
@id("consumer.main") fn main()->i64 {
 let row=Imported{n:local(local(i64_from_usize(byte_len(array_as_slice([1u8,2u8])))))};
 match row {Imported{n}=>n,}
}
"#;
    for source in [
        consumer.to_owned(),
        consumer
            .replace(
                "use type",
                "use function @id(\"provider.read\") from provider as remote;\nuse type",
            )
            .replace("local(local(", "remote(local("),
    ] {
        let programs = [provider, source.as_str()]
            .into_iter()
            .enumerate()
            .map(|(i, s)| {
                crate::parse(
                    s,
                    std::path::Path::new(if i == 0 {
                        "provider.spx"
                    } else {
                        "consumer.spx"
                    }),
                )
                .unwrap()
            })
            .collect::<Vec<_>>();
        let authored = super::super::index_authored(&programs).unwrap();
        let paths = programs
            .iter()
            .map(|p| (p.module.as_str(), p.path.as_str()))
            .collect::<BTreeMap<_, _>>();
        let mut original = Vec::new();
        let mut selected = Vec::new();
        collect_expected_edges_impl::<true, true>(
            &programs[1],
            &programs,
            &paths,
            &authored,
            &mut original,
        )
        .unwrap();
        collect_expected_edges(&programs[1], &programs, &paths, &authored, &mut selected).unwrap();
        assert_eq!(selected, original);
        // Bind every edge field and vector order to the same serialized bytes.
        let bytes = |edges: &[super::super::WorkspaceEdge]| {
            serde_json::to_vec(
                &edges
                    .iter()
                    .map(|e| {
                        (
                            &e.caller_path,
                            &e.caller,
                            &e.target_path,
                            &e.target,
                            e.kind,
                            e.site,
                            &e.expression,
                            &e.ast_path,
                            &e.alias,
                            e.ordinal,
                        )
                    })
                    .collect::<Vec<_>>(),
            )
            .unwrap()
        };
        assert_eq!(bytes(&selected), bytes(&original));
        assert!(selected
            .iter()
            .any(|e| e.kind == "type_reference" && e.target == "provider.record"));
        assert_eq!(
            selected.iter().filter(|e| e.kind == "call").count(),
            usize::from(source.contains("as remote"))
        );
    }
}

#[test]
fn signature_paths_preserve_imported_edges_and_only_charge_possible_references() {
    use crate::bounded_output::{
        active_refused, reserve_active_required, with_limit_usage_refusal,
    };
    use crate::test_allocation_observer::measure;

    let provider = r#"module provider;
@id("p.base") class Base { @id("p.base.x") x: i64, }
@id("p.row") record Row { @id("p.row.n") n: i64, }
@id("p.read") fn read(x:i64)->i64 {x}
"#;
    let common = r#"@id("c.wrap") record Wrap<T> { @id("c.wrap.v") value:T, }
@id("c.plain") fn plain(n:i64)->i64 requires remote(n) >= 0 {remote(n)}
@id("c.local") fn local(n:Wrap<i64>)->i64 {n.value}
"#;
    let mixed = r#"@id("c.child") class Child : Parent {
    @id("c.child.flag") flag:bool,
    @id("c.child.method") fn inspect(self:Child, r:Imported)->i64 {remote(r.n)}
}
@id("c.choice") variant Choice {
    @id("c.choice.a") A { @id("c.choice.x") x:Imported, @id("c.choice.y") y:i64, },
}
@id("c.nested") fn nested(n:Wrap<Imported>)->Imported {n.value}
@id("c.shadow") fn shadow<Imported>(n:Imported)->Imported {n}
"#;
    for has_types in [false, true] {
        let mut consumer = String::from(
            "module consumer;\nuse function @id(\"p.read\") from provider as remote;\n",
        );
        if has_types {
            consumer.push_str(
                "use type @id(\"p.row\") from provider as Imported;\nuse type @id(\"p.base\") from provider as Parent;\n",
            );
        }
        consumer.push_str(common);
        if has_types {
            consumer.push_str(mixed);
        }
        let programs = [
            crate::parse(provider, "provider.spx").unwrap(),
            crate::parse(&consumer, "consumer.spx").unwrap(),
        ];
        let authored = super::super::index_authored(&programs).unwrap();
        let paths = programs
            .iter()
            .map(|p| (p.module.as_str(), p.path.as_str()))
            .collect::<BTreeMap<_, _>>();
        let mut reference = Vec::new();
        collect_expected_edges_impl::<false, true>(
            &programs[1],
            &programs,
            &paths,
            &authored,
            &mut reference,
        )
        .unwrap();
        assert!(reference
            .iter()
            .any(|e| e.kind == "call" && e.site == "requires"));
        assert!(!reference
            .iter()
            .any(|e| e.kind == "type_reference" && e.caller == "c.shadow"));
        if has_types {
            for path in [
                "type.c.child.extends",
                "function.c.child.method.param.1",
                "type.c.choice.case.0.field.0",
                "function.c.nested.param.0.argument.0",
                "function.c.nested.return",
            ] {
                assert!(
                    reference
                        .iter()
                        .any(|e| e.kind == "type_reference" && e.ast_path == path),
                    "{path}: {reference:?}"
                );
            }
        }
        let observe = |eager, limit| {
            let ((ok, over, spent, first), heap) = measure(|| {
                with_limit_usage_refusal(limit, || {
                    let mut edges = Vec::new();
                    let walk = if eager {
                        collect_expected_edges_impl::<false, true>
                    } else {
                        collect_expected_edges
                    };
                    let result = walk(&programs[1], &programs, &paths, &authored, &mut edges);
                    if active_refused() {
                        assert!(!reserve_active_required(1));
                        return false;
                    }
                    result.unwrap();
                    assert_eq!(edges, reference);
                    true
                })
            });
            assert!(!heap.invalid && heap.live == 0 && heap.allocated == heap.freed);
            assert_eq!(ok, !over);
            assert_eq!(over, first.is_some());
            (spent, first, heap.allocated)
        };
        let old = observe(true, usize::MAX);
        let new = observe(false, usize::MAX);
        assert!(old.0 > new.0 && old.2 > new.2);
        for (eager, stats) in [(true, old), (false, new)] {
            assert!(stats.1.is_none());
            assert_eq!(observe(eager, stats.0), stats);
            let short = observe(eager, stats.0 - 1);
            let denied = short.1.unwrap();
            assert_eq!(denied.remaining + short.0, stats.0 - 1);
            assert!(denied.requested > denied.remaining);
        }
        eprintln!(
            "OPT3380 mixed={has_types} ledger={}->{} requested={}->{}",
            old.0, new.0, old.2, new.2
        );
    }
}
