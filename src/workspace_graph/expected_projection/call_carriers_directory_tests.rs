//! Complete immediate-pre-directory proof and immutable-header DATA controls.
use super::*;
use crate::test_allocation_observer;
use sha2::{Digest, Sha256};

fn parse(source: &str) -> Program {
    crate::parse(source, "ordinary.spx").unwrap()
}
fn padding(n: usize) -> String {
    (0..n)
        .map(|i| format!("@id(\"ordinary.pad{i}\") fn pad{i}()->i64{{0}} "))
        .collect()
}
fn flat(headers: usize, groups: usize, reverse: bool) -> String {
    assert!(headers >= 2);
    let mut functions: Vec<_> = (0..headers - 2)
        .map(|i| format!("@id(\"ordinary.f{i}\") fn f{i}()->i64{{{i}}} "))
        .collect();
    if reverse {
        functions.reverse();
    }
    let params = (0..16)
        .map(|i| format!("a{i}:i64"))
        .collect::<Vec<_>>()
        .join(",");
    let args = (0..16)
        .map(|i| {
            if headers == 2 {
                "0".to_owned()
            } else {
                format!("f{}()", i % (headers - 2))
            }
        })
        .collect::<Vec<_>>()
        .join(",");
    let statements = format!("sink({args});").repeat(groups);
    format!(
        "module ordinary; {} @id(\"ordinary.sink\") fn sink({params})->i64{{a0}} @id(\"ordinary.main\") fn main()->i64{{{}0}}",
        functions.join(""),
        statements,
    )
}
// Only call-site text changes: globally replacing f1() also renames its
// declaration and correctly makes the original multiset ambiguous.
fn warm_calls(source: &str, balanced: bool) -> String {
    let (header, body) = source.split_once("fn main()->i64{").unwrap();
    let mut body = body.to_owned();
    for i in 1..16 {
        body = body.replace(&format!("f{i}()"), "f0()");
    }
    if balanced {
        let statements = body.strip_suffix("0}").unwrap();
        let mut level: Vec<String> = statements
            .split(';')
            .filter(|call| !call.is_empty())
            .map(str::to_owned)
            .collect();
        assert!(!level.is_empty() && level.len().is_power_of_two());
        while level.len() > 1 {
            level = level
                .chunks_exact(2)
                .map(|pair| format!("({}+{})", pair[0], pair[1]))
                .collect();
        }
        body = format!("{}}}", level.pop().unwrap());
    }
    format!("{header}fn main()->i64{{{body}")
}

fn parity(program: &Program, index: &Index<'_>, imports: bool) -> (Proof, Census) {
    let old = super::super::before_directory::count(program, index, imports);
    take_census();
    let current = count(program, index, imports);
    let census = take_census();
    assert_eq!(
        current.roots, old.roots,
        "complete pre-directory root census"
    );
    (current, census)
}

fn assert_linear_fallback_invoice(program: &Program, index: &Index<'_>) {
    use super::super::{before_directory, tests};
    let old = before_directory::count(program, index, true);
    let fallback = tests::scratch_before(|| tests::before_names(|| count(program, index, true)));
    assert_eq!(fallback.roots, old.roots);
    assert_eq!(
        fallback.bytes + size_of::<before_directory::Proof>(),
        old.bytes + size_of::<Proof>() + EMPTY_SELECTOR
    );
}

#[test]
fn complete_before_source_and_all_header_capacity_boundaries_are_retained() {
    let physical_before = include_str!("call_carriers_before_directory.rs");
    let formatted_import = "use super::{call_identity, AuthoredDeclaration};";
    let original_import = "use super::{AuthoredDeclaration, call_identity};";
    assert_eq!(physical_before.matches(formatted_import).count(), 1);
    let original_before = physical_before.replacen(formatted_import, original_import, 1);
    let before = crate::source_reflows_merge::main_e177_final_inputs::value_direct(
        "src/workspace_graph/expected_projection/call_carriers_before_directory.rs",
        "87142dc1b3f98f9d381459f0f4f8925c807d28645aa0646ea453eea3c63cc512",
        include_str!("call_carriers_before_directory.rs"),
    );
    let before = before.as_str();
    assert_eq!(
        original_before, before,
        "whole incoming formatter restoration equals the independently acquired original"
    );
    assert_eq!(
        format!("{:x}", crate::digest_hex::LowerHex(&Sha256::digest(before))),
        "87142dc1b3f98f9d381459f0f4f8925c807d28645aa0646ea453eea3c63cc512",
    );
    let physical_root = include_str!("call_carriers.rs");
    assert_eq!(physical_root.matches(formatted_import).count(), 1);
    let original_root = physical_root.replacen(formatted_import, original_import, 1);
    assert_eq!(
        original_root.replacen(original_import, formatted_import, 1),
        physical_root
    );
    let root = crate::source_reflows_merge::main_e177_final_inputs::value_direct(
        "src/workspace_graph/expected_projection/call_carriers.rs",
        "84802a57f88f708bbc10da608f169ebedba8307677b2e6858cd8e0850c505aaa",
        include_str!("call_carriers.rs"),
    );
    let linear = root.split("\n#[cfg(test)]").next().unwrap();
    assert_eq!(linear.matches("fn count_linear(").count(), 1);
    assert_eq!(
        linear.replacen("fn count_linear(", "pub(super) fn count(", 1),
        before
    );
    let empty = crate::parse("module ordinary; ", "ordinary.spx").unwrap_err();
    assert_eq!(empty.code, "SPX-P101");
    assert_eq!(empty.message, "a module must declare at least one function");
    assert_eq!(empty.path.as_deref(), Some("ordinary.spx"));
    assert_eq!(
        empty.span.as_ref().map(|s| (s.line, s.column)),
        Some((1, 18))
    );
    assert!(empty.help.is_none());
    for n in [0, 1, 63, 64, 128, 129, 512, 513] {
        let mut program = parse(&format!("module ordinary; {}", padding(n.max(1))));
        if n == 0 {
            // Defensive raw-header DATA boundary, not frontend admission.
            program.functions.clear();
        }
        let programs = [program];
        let index = crate::workspace_graph::index_authored(&programs).unwrap();
        let (current, census) = parity(&programs[0], &index, true);
        assert_eq!(current.roots, 0);
        if (64..=512).contains(&n) {
            assert_eq!((census.builds, census.rows), (1, n));
            assert!(census.sort_compares > 0);
        } else {
            assert_eq!((census.builds, census.rows, census.queries), (0, 0, 0));
            assert_linear_fallback_invoice(&programs[0], &index);
        }
    }
}

#[test]
fn sorted_multiset_keeps_every_actual_borrow_duplicate_and_order_independent_member() {
    for reverse in [false, true] {
        let program = parse(&flat(128, 1, reverse));
        let mut proof = Proof::default();
        let mut directory = Directory::<128> {
            rows: [Header::EMPTY; 128],
            len: 0,
            last: None,
        };
        directory.populate(&program, true, &mut proof);
        assert_eq!(directory.len, program.functions.len());
        directory.sort(&mut proof);
        assert!(directory.rows.windows(2).all(|p| p[0].name <= p[1].name));
        for function in &program.functions {
            let matches: Vec<_> = directory
                .rows
                .iter()
                .filter(|r| r.name == function.name)
                .collect();
            assert_eq!(matches.len(), 1);
            assert!(
                matches!(&matches[0].source, Source::Function(found) if std::ptr::eq(*found, function))
            );
        }
        assert!(!std::mem::needs_drop::<Directory<'_, 128>>());
        assert_eq!(
            size_of::<Directory<'_, 128>>(),
            128 * size_of::<Header<'_>>() + size_of::<usize>() + size_of::<Option<usize>>()
        );
        assert_eq!(
            size_of::<Directory<'_, 512>>(),
            512 * size_of::<Header<'_>>() + size_of::<usize>() + size_of::<Option<usize>>()
        );
        let programs = [program];
        let index = crate::workspace_graph::index_authored(&programs).unwrap();
        let ((current, census), allocation) =
            test_allocation_observer::measure(|| parity(&programs[0], &index, true));
        assert_eq!(current.roots, 16);
        assert_eq!(census.queries, 16);
        assert_eq!(census.rows, 128);
        assert!(census.query_compares > 0);
        assert!(!allocation.invalid, "{allocation:?}");
        assert_eq!(
            (
                allocation.allocations,
                allocation.allocated,
                allocation.freed,
                allocation.live
            ),
            (0, 0, 0, 0)
        );
    }
}

#[test]
fn indexed_live_header_hostility_and_disabled_imports_match_complete_old_proof() {
    let provider = parse("module provider; @id(\"provider.f\") fn f()->i64{1}");
    let consumer = parse(&format!(
        "module ordinary; use function @id(\"provider.f\") from provider as f; {} @id(\"ordinary.main\") fn main()->i64{{f()}}",
        padding(63),
    ));
    let programs = [provider, consumer];
    let index = crate::workspace_graph::index_authored(&programs).unwrap();
    assert_eq!(parity(&programs[1], &index, true).0.roots, 1);
    assert_eq!(parity(&programs[1], &index, false).0.roots, 0);
    for mutation in 0..7 {
        let mut candidate = programs[1].clone();
        match mutation {
            0 => candidate.module_uses[0].target_module = "foreign".into(),
            1 => candidate.module_uses[0].persistent_id = "absent".into(),
            2 => candidate.module_uses.push(candidate.module_uses[0].clone()),
            3 => candidate.module_uses[0].kind = ModuleUseKind::Type,
            4 => {
                let mut function = programs[0].functions[0].clone();
                function.stable_id = "ordinary.local".into();
                candidate.functions.push(function);
            }
            5 => {
                candidate.functions.last_mut().unwrap().body =
                    parse("module ordinary; @id(\"temporary\") fn main()->i64{f(1)}")
                        .functions
                        .remove(0)
                        .body
            }
            _ => {
                candidate.functions.last_mut().unwrap().body =
                    parse("module ordinary; @id(\"temporary\") fn main()->i64{let f = 1; f()}")
                        .functions
                        .remove(0)
                        .body
            }
        }
        assert_eq!(
            parity(&candidate, &index, true).0.roots,
            0,
            "mutation {mutation}"
        );
    }
    for body in [
        "f<i64>()",
        "missing()",
        "let x = f(); x",
        "let x = fn()->i64{f()}; x()",
    ] {
        let candidate = parse(&format!(
            "module ordinary; {} @id(\"ordinary.f\") fn f()->i64{{1}} @id(\"ordinary.main\") fn main()->i64{{{body}}}",
            padding(62)
        ));
        assert_eq!(parity(&candidate, &index, true).0.roots, 0, "{body}");
    }
    let candidate = parse(&format!(
        "module ordinary; {} @id(\"ordinary.f\") fn f<T>()->i64{{1}} @id(\"ordinary.main\") fn main()->i64{{f()}}",
        padding(62)
    ));
    assert_eq!(parity(&candidate, &index, true).0.roots, 0);
    let candidate = parse(&format!(
        "module ordinary; {} @id(\"ordinary.f\") fn f()->i64{{1}} @id(\"ordinary.host\") interface Host permits {{}} {{ @id(\"host.f\") import rust fn f()->i64 effects {{}} failure infallible; }} @id(\"ordinary.main\") fn main()->i64{{f()}}",
        padding(62)
    ));
    assert_eq!(parity(&candidate, &index, true).0.roots, 0);
}

#[test]
fn full_cold_invoice_retains_short_losses_and_genuine_dense_net_gate() {
    for (headers, groups) in [(2, 1), (64, 0), (128, 0), (512, 128)] {
        let mut source = flat(headers, groups, false);
        if headers == 512 {
            let mut ambiguous = source.clone();
            for i in 1..16 {
                ambiguous = ambiguous.replace(&format!("f{i}()"), "f0()");
            }
            let programs = [parse(&ambiguous)];
            let index = crate::workspace_graph::index_authored(&programs).unwrap();
            let old = super::super::tests::before_names(|| {
                super::super::before_directory::count(&programs[0], &index, true)
            });
            let (proof, census) = parity(&programs[0], &index, true);
            assert_eq!(
                (old.roots, proof.roots, census.queries),
                (0, 0, 16 * groups)
            );
            source = warm_calls(&source, false);
        }
        let program = parse(&source);
        let programs = [program];
        let index = crate::workspace_graph::index_authored(&programs).unwrap();
        let old = super::super::tests::before_names(|| {
            super::super::before_directory::count(&programs[0], &index, true)
        });
        let (current, census) = parity(&programs[0], &index, true);
        if headers == 2 {
            assert_eq!((census.builds, census.rows, census.queries), (0, 0, 0));
            assert_linear_fallback_invoice(&programs[0], &index);
        } else if groups == 0 {
            assert!(
                current.bytes > old.bytes,
                "cold directory regression must remain visible"
            );
            assert_eq!(census.queries, 0);
        } else {
            assert!(census.last_hits > 0);
            assert_eq!((current.roots, census.queries), (16 * groups, 16 * groups));
            assert!(
                current.bytes < old.bytes,
                "full typed cold/sort/query invoice must beat the complete old scan: old={} current={} census={census:?}",
                old.bytes,
                current.bytes
            );
        }
    }
}

struct RestoreBuilderLimit(usize);
impl Drop for RestoreBuilderLimit {
    fn drop(&mut self) {
        crate::workspace_graph::ACTIVE_BUILDER_LIMIT.with(|limit| limit.set(self.0));
    }
}

#[test]
fn current_exact_short_zero_and_source_drift_keep_real_forecast_order_and_drop() {
    use crate::workspace_graph::expected_projection::cached_exact::{self, Retention};
    let program = parse(&flat(64, 1, false));
    let programs = [program];
    let index = crate::workspace_graph::index_authored(&programs).unwrap();
    let current = parity(&programs[0], &index, true).0;
    assert_eq!(current.roots, 16);
    for retention in [Retention::Parsed, Retention::Semantic] {
        let expected = cached_exact::summed(&programs, &index, retention).unwrap();
        let _restore = RestoreBuilderLimit(
            crate::workspace_graph::ACTIVE_BUILDER_LIMIT.with(|limit| limit.replace(expected.1)),
        );
        assert_eq!(
            cached_exact::summed(&programs, &index, retention).unwrap(),
            expected
        );
        for limit in [expected.1 - 1, 0] {
            crate::workspace_graph::ACTIVE_BUILDER_LIMIT.with(|v| v.set(limit));
            let first = cached_exact::summed(&programs, &index, retention).unwrap_err();
            let second = cached_exact::summed(&programs, &index, retention).unwrap_err();
            assert_eq!(
                first, second,
                "all six diagnostic fields, sticky repeated refusal"
            );
            assert!(first.iter().all(|d| d.code == "SPX-G171"));
        }
    }
    // The directory never survives count(): new source bytes and live headers
    // are read again; no successful classification or provider verdict is cached.
    let mut changed = programs[0].clone();
    changed.functions[0].name = "renamed".into();
    assert_eq!(parity(&changed, &index, true).0.roots, 15);
    assert_eq!(parity(&programs[0], &index, true).0.roots, 16);
}

#[test]
fn complete_pre898_forecast_comparison_discloses_every_cold_and_dense_row() {
    use crate::workspace_graph::expected_projection::{
        cached_exact::Retention, call_carriers_original, dependency_identity_max, held_projection,
        shared_local_callees, HIR_IDENTITY_COPY_FACTOR,
    };
    for (headers, groups, shape) in [
        (2, 1, 0),
        (64, 0, 0),
        (128, 1, 0),
        (512, 128, 0),
        (64, 128, 1), // complete original duplicate-header negative
        (64, 128, 2), // repeated warm statement calls
        (64, 128, 3), // same calls, balanced value tree and no shadow names
    ] {
        let mut source = flat(headers, groups, false);
        if shape == 1 {
            for i in 1..16 {
                source = source.replace(&format!("f{i}()"), "f0()");
            }
        } else if shape >= 2 {
            source = warm_calls(&source, shape == 3);
        }
        let programs = [parse(&source)];
        let index = crate::workspace_graph::index_authored(&programs).unwrap();
        let program = &programs[0];
        let maximum = dependency_identity_max(program, &index, &programs).unwrap();
        let before_directory = super::super::tests::before_names(|| {
            super::super::before_directory::count(program, &index, true)
        });
        let current_proof = count(program, &index, true);
        assert_eq!(current_proof.roots, before_directory.roots);
        if shape == 1 {
            assert_eq!(current_proof.roots, 0, "original duplicate headers refuse");
        } else if shape == 2 {
            assert_eq!(current_proof.roots, 16 * groups);
        } else if shape == 3 {
            // Every sink is also a free binary operand; all original argument
            // calls remain. No padding or borrowed semantic authority.
            assert_eq!(current_proof.roots, 17 * groups);
            let crate::ast::ExprKind::Block { statements, .. } =
                &program.functions.last().unwrap().body.kind
            else {
                panic!("parsed main remains an ordinary block");
            };
            assert!(statements.is_empty());
        }
        for (mode, retention) in [
            (5, Retention::Parsed),
            (6, Retention::Parsed),
            (7, Retention::Semantic),
        ] {
            let old = call_carriers_original::synthetic_builder_bytes_scoped_with_retention_with_registry(
                program, &index, &programs, Some(maximum), true, (mode, retention), None,
            ).unwrap();
            let forecast = || {
                held_projection::synthetic_builder_bytes_scoped_with_retention_with_registry(
                    program,
                    &index,
                    &programs,
                    Some(maximum),
                    true,
                    (mode, retention),
                    None,
                )
            };
            let current = match forecast() {
                Ok(current) => current,
                Err(errors) => {
                    let cap = crate::workspace_graph::MAX_BUILDER_BYTES;
                    assert_eq!(groups, 128, "a cold fixture must fit the ordinary limit");
                    assert_eq!(
                        errors,
                        vec![crate::workspace_graph::limit_error("builder_bytes", cap)]
                    );
                    // Observe the full invoice even when the ordinary forecast
                    // refuses. The synthetic counter never constructs HIR.
                    let _restore = RestoreBuilderLimit(
                        crate::workspace_graph::ACTIVE_BUILDER_LIMIT
                            .with(|limit| limit.replace(2 * cap)),
                    );
                    let measured = forecast().unwrap();
                    assert!(measured.raw_clone_and_hir > cap);
                    eprintln!("AUTHORED_HEADER_DIRECTORY mode={mode} retention={retention:?} headers={headers} groups={groups} shape={shape} over_cap_forecast={} cap={cap} current_refusal={errors:?}", measured.raw_clone_and_hir);
                    measured
                }
            };
            let copies = match retention {
                Retention::Parsed | Retention::SharedProject => 1,
                Retention::Semantic => 2,
            };
            let auxiliary = size_of::<crate::hir::ResolvedBinding>()
                + size_of::<crate::hir::ResolvedStatement>()
                + size_of::<crate::hir::ResolvedFieldInitializer>()
                + size_of::<crate::hir::ResolvedMatchArm>()
                + size_of::<crate::hir::ResolvedMatchPatternField>()
                + size_of::<crate::hir::ResolvedRecordMatchPatternField>();
            let (local_fee, local_identity_bytes) = if mode == 6 {
                let proof = shared_local_callees::costs(shared_local_callees::Context {
                    program,
                    authored: &index,
                    programs: &programs,
                })
                .unwrap();
                (
                    proof.bytes,
                    proof.slots * maximum * HIR_IDENTITY_COPY_FACTOR,
                )
            } else {
                (0, 0)
            };
            assert_eq!(
                current.retained_clone_and_hir
                    + copies * current_proof.roots * auxiliary
                    + local_identity_bytes,
                old.retained_clone_and_hir + current_proof.bytes + local_fee
            );
            if shape >= 2 {
                use std::cmp::Ordering::{Greater, Less};
                let expected = if mode == 7 || (mode == 5 && shape == 2) {
                    Less
                } else {
                    Greater
                };
                // Before the empty-name selector the balanced tree lost
                // in mode 5. Retain that strict historical direction, and
                // independently require the exact savings and crossover.
                let current_direction = if shape == 3 && mode == 5 {
                    let previous = super::super::joint::empty_tests::previous(forecast).unwrap();
                    assert_eq!(
                        previous
                            .retained_clone_and_hir
                            .cmp(&old.retained_clone_and_hir),
                        expected,
                    );
                    let packed = size_of::<([usize; 24], [&str; 2], [bool; 4])>();
                    let selector = size_of::<[usize; 2]>() + size_of::<[bool; 2]>();
                    assert_eq!(
                        current.retained_clone_and_hir + 17 * groups * (packed - selector),
                        previous.retained_clone_and_hir,
                    );
                    Less
                } else {
                    expected
                };
                assert_eq!(
                    current
                        .retained_clone_and_hir
                        .cmp(&old.retained_clone_and_hir),
                    current_direction,
                    "complete pre898 comparison at shape {shape}, mode {mode}: old={} current={}",
                    old.retained_clone_and_hir,
                    current.retained_clone_and_hir,
                );
            }
            // This complete pre898 comparison is separate from beating the
            // immediate linear proof. Negative rows remain explicit; neither
            // test supplies application adoption authority or cap changes.
            eprintln!(
                "AUTHORED_HEADER_DIRECTORY mode={mode} retention={retention:?} headers={headers} groups={groups} shape={shape} copies={copies} roots={} pre898={} immediate_linear={} current={} old_proof={} current_proof={} auxiliary={auxiliary} local_fee={local_fee} local_identity_bytes={local_identity_bytes}",
                current_proof.roots,
                old.retained_clone_and_hir,
                current.retained_clone_and_hir - current_proof.bytes + before_directory.bytes,
                current.retained_clone_and_hir,
                before_directory.bytes,
                current_proof.bytes
            );
        }
    }
}

#[test]
fn warm_raw_position_rechecks_arity_multiplicity_and_live_provider_header() {
    let provider = parse("module provider; @id(\"provider.f\") fn f()->i64{1}");
    let consumer = parse(&format!(
        "module ordinary; use function @id(\"provider.f\") from provider as f; {} @id(\"ordinary.main\") fn main()->i64{{f() + f(1)}}",
        padding(63)
    ));
    let programs = [provider, consumer];
    let mut index = crate::workspace_graph::index_authored(&programs).unwrap();
    assert_eq!(parity(&programs[1], &index, true).0.roots, 1);
    let mut directory = Directory::<128> {
        rows: [Header::EMPTY; 128],
        len: 0,
        last: None,
    };
    let mut proof = Proof::default();
    directory.populate(&programs[1], true, &mut proof);
    directory.sort(&mut proof);
    take_census();
    assert!(directory.target(&index, "f", 0, &mut proof));
    assert!(!directory.target(&index, "f", 1, &mut proof));
    assert_eq!(take_census().last_hits, 1);
    index.remove("provider.f");
    assert!(
        !directory.target(&index, "f", 0, &mut proof),
        "warm raw position grants no provider authority"
    );
    assert_eq!(take_census().last_hits, 1);
    let mut duplicate = programs[1].clone();
    duplicate.module_uses.push(duplicate.module_uses[0].clone());
    assert_eq!(parity(&duplicate, &index, true).0.roots, 0);
}

#[test]
fn paid_empty_names_compare_complete_cold_and_balanced_forecasts() {
    use super::super::joint::empty_tests::previous;
    use crate::workspace_graph::expected_projection::{
        cached_exact, dependency_identity_max, shared_local_callees,
    };
    use std::cell::Cell;

    let selector = size_of::<[usize; 2]>() + size_of::<[bool; 2]>();
    let packed = size_of::<([usize; 24], [&str; 2], [bool; 4])>();
    let lazy = size_of::<([usize; 30], [&Cell<usize>; 2], [&str; 2], [bool; 6])>();
    for (label, text, calls, empty) in [
        (
            "dense",
            warm_calls(&flat(64, 128, false), true),
            17 * 128,
            true,
        ),
        ("cold", flat(64, 0, false), 0, true),
        (
            "bound",
            "module cold; @id(\"f\") fn f()->i64{1} @id(\"m\") fn main()->i64{let x=1; f()+x}"
                .into(),
            1,
            false,
        ),
    ] {
        let programs = [parse(&text)];
        let authored = crate::workspace_graph::index_authored(&programs).unwrap();
        let program = &programs[0];
        let maximum = dependency_identity_max(program, &authored, &programs).unwrap();
        let observe = || {
            let root = count(program, &authored, true);
            assert_eq!(root.roots, calls);
            let cached =
                cached_exact::summed(&programs, &authored, cached_exact::Retention::Parsed)
                    .unwrap();
            let (full, retained) = shared_local_callees::modular_pair::selected_estimates(
                program,
                &authored,
                &programs,
                Some(maximum),
                6,
                true,
                None,
            )
            .unwrap();
            [
                cached.1,
                full.retained_clone_and_hir,
                retained.retained_clone_and_hir,
            ]
        };
        let old = previous(observe);
        let new = observe();
        for ((a, b), filter) in old.into_iter().zip(new).zip([packed, lazy, lazy]) {
            let removed = if empty { calls * filter } else { 0 };
            assert_eq!(b + removed, a + calls * selector, "{label}");
        }
        eprintln!("EMPTY_NAME_FORECAST {label} calls={calls} before={old:?} after={new:?}");
    }
}

#[test]
fn same_query_header_borrow_keeps_both_warm_receivers_and_exact_invoice() {
    use super::super::joint::{Loan, Lookup};
    let programs = [parse(&flat(64, 1, false))];
    let index = crate::workspace_graph::index_authored(&programs).unwrap();
    let mut setup = Proof::default();
    let mut directory = Directory::<128> {
        rows: [Header::EMPTY; 128],
        len: 0,
        last: None,
    };
    directory.populate(&programs[0], true, &mut setup);
    directory.sort(&mut setup);
    assert!(directory.target(&index, "f0", 0, &mut setup));
    let position = directory.last.unwrap();
    assert!(position + 1 < directory.len);
    let Source::Function(function) = directory.rows[position].source else {
        panic!("the local header must survive sorting");
    };
    let mut common = Proof::default();
    assert!(!compiler_dispatch("f0", 0, &mut common));
    // Name equality, neighbour equality and the entire local target tail.
    let index_row = 2 * size_of::<(&[Header<'_>; 128], usize, &Header<'_>)>();
    let spelling = index_row + 4 * size_of::<&str>() + 2 * size_of::<bool>();
    common.bytes += 2 * spelling
        + size_of::<(usize, usize, bool)>()
        + size_of::<&Source<'_>>()
        + size_of::<(&&Function, &Function)>()
        + size_of::<&Function>();
    common.charge(&function);
    common.charge(&true);
    let previous = size_of::<(Option<usize>, Option<usize>, usize, bool)>()
        + size_of::<usize>()
        + size_of::<Option<usize>>()
        + size_of::<(Option<usize>, usize, usize)>()
        + index_row;
    let borrowed = size_of::<Option<usize>>()
        + size_of::<bool>()
        + 2 * size_of::<(usize, &Header<'_>)>()
        + size_of::<&Header<'_>>();
    assert!(borrowed < previous);
    take_census();
    let mut direct = Proof::default();
    let mut joint = Proof::default();
    let ((admitted, loan), heap) = test_allocation_observer::measure(|| {
        (
            directory.target(&index, "f0", 0, &mut direct),
            Lookup::target(&mut directory, &index, "f0", 0, &mut joint),
        )
    });
    assert!(admitted && loan.auxiliary && std::ptr::eq(loan.local.unwrap(), function));
    assert!(!heap.invalid && heap.allocations == 0 && heap.live == 0);
    assert_eq!(take_census().last_hits, 2);
    assert_eq!(direct.bytes, common.bytes + borrowed);
    assert_eq!(joint.bytes, direct.bytes + 2 * size_of::<Loan<'_>>());
    eprintln!(
        "OPT3291 previous={} current={} saved={}",
        common.bytes + previous,
        direct.bytes,
        previous - borrowed
    );

    let mut ambiguous = programs[0].clone();
    ambiguous.functions[1].name = "f0".into();
    let mut repeated = Directory::<128> {
        rows: [Header::EMPTY; 128],
        len: 0,
        last: None,
    };
    repeated.populate(&ambiguous, true, &mut setup);
    repeated.sort(&mut setup);
    assert!(!repeated.target(&index, "f0", 0, &mut setup));
    take_census();
    assert!(!repeated.target(&index, "f0", 0, &mut setup));
    let denied = Lookup::target(&mut repeated, &index, "f0", 0, &mut setup);
    assert!(!denied.auxiliary && denied.local.is_none());
    assert_eq!(take_census().last_hits, 2);
}
