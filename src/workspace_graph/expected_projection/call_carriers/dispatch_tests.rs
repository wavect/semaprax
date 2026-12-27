//! The entire previous predicate remains executable with its original fee.
use super::*;
use crate::bounded_output::with_limit_usage_refusal;

thread_local! {
    static PREVIOUS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(in super::super) fn previous_selected() -> bool {
    // The complete pre-directory invoice uses both historical selectors.
    (scratch_before_selected() && before_names_selected()) || PREVIOUS.with(std::cell::Cell::get)
}

fn before<T>(run: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            PREVIOUS.with(|v| v.set(self.0));
        }
    }
    let _restore = Restore(PREVIOUS.with(|v| v.replace(true)));
    run()
}

pub(in super::super) fn previous(name: &str, proof: &mut Proof) -> bool {
    let result = crate::vec_ops::field_unique::literal_call(name)
        || name == crate::vec_ops::field_update::NAME
        || name == crate::vec_field::NAME
        || name == crate::literal_format::NAME
        || crate::string_ops::by_name(name).is_some()
        || crate::str_ops::by_name(name).is_some()
        || crate::vec_ops::by_name(name).is_some()
        || crate::box_ops::by_name(name).is_some()
        || crate::iterator_ops::by_name(name).is_some()
        || crate::list_ops::by_name(name).is_some()
        || crate::map_ops::by_name(name).is_some()
        || crate::byte_ops::by_name(name).is_some()
        || crate::host_io_ops::by_name(name).is_some()
        || crate::command_io_ops::by_name(name).is_some();
    proof.charge(&(name, result));
    result
}

fn census(programs: &[Program], imports: bool) -> [usize; 4] {
    let authored = crate::workspace_graph::index_authored(programs).unwrap();
    let program = &programs[0];
    let context = crate::workspace_graph::expected_projection::shared_local_callees::Context {
        program,
        authored: &authored,
        programs,
    };
    let (counts, refused, _, _) = with_limit_usage_refusal(usize::MAX, || {
        [
            count_linear(program, &authored, imports).roots,
            count(program, &authored, imports).roots,
            count_joint(context, imports).unwrap().0.roots,
            count_modular(context, imports).unwrap().0.roots,
        ]
    });
    assert!(!refused);
    counts
}

#[test]
fn carrier_dispatch_rechecks_arity_and_intrinsics_on_local_and_imported_headers() {
    for padding in [0, 64] {
        let mut prefix = String::new();
        for i in 0..padding {
            prefix.push_str(&format!("@id(\"pad{i}\") fn pad{i}()->i64{{0}} "));
        }
        for (name, params, args, current, previous) in [
            ("i64_min", "", "", 1, 0),
            ("i64_max", "", "", 1, 0),
            ("i64_min", "x:i64,y:i64", "1,2", 0, 0),
            ("i64_max", "x:i64,y:i64", "1,2", 0, 0),
            ("stdin_stream_chunk", "x:i64", "1", 0, 1),
            ("stdin_stream_eof", "x:i64", "1", 0, 1),
            ("ordinary", "", "", 1, 1),
        ] {
            // Hostile declarations are raw forecast inputs. Even a matching
            // arity cannot authorize the carrier credit for a compiler call.
            let function = format!("@id(\"target\") fn {name}({params})->i64{{1}}");
            let body = format!("{prefix}@id(\"entry\") fn main()->i64{{{name}({args})}}");
            let local = [parse(&format!("module consumer; {function} {body}"))];
            let imported = [
                parse(&format!(
                    "module consumer; use function @id(\"target\") from provider as {name}; {body}"
                )),
                parse(&format!("module provider; {function}")),
            ];
            for programs in [local.as_slice(), imported.as_slice()] {
                assert_eq!(before(|| census(programs, true)), [previous; 4], "{name}");
                assert_eq!(census(programs, true), [current; 4], "{name}");
            }
            assert_eq!(census(&imported, false), [0; 4]);
        }
    }
}

#[test]
fn nullary_integer_constants_price_actual_carriers_and_dispatch_in_the_forecast() {
    for name in ["i64_min", "i64_max", "ordinary"] {
        let source = format!(
            "module ord; @id(\"target\") fn {name}()->i64{{1}} @id(\"entry\") fn main()->i64{{{name}()}}"
        );
        let checked = crate::check(&source, "ordinary.spx").unwrap();
        let resolved = crate::hir::resolve(&checked).unwrap();
        crate::hir::validate(&resolved).unwrap();
        assert_eq!(
            resolved
                .functions
                .iter()
                .map(|f| hir(&f.body, false).1)
                .sum::<usize>(),
            1
        );
        let prior = before(|| proof(&source));
        let current = proof(&source);
        assert_eq!(current.roots, 1);
        assert_eq!(prior.roots, usize::from(name == "ordinary"));
        // Unchanged ordinary lookup pays exactly the extra dispatch bank.
        // The two constants now also pay the previously skipped full scan.
        if name == "ordinary" {
            assert_eq!(current.bytes, prior.bytes + DISPATCH_EXTRA);
        } else {
            assert!(current.bytes > prior.bytes + DISPATCH_EXTRA);
        }
        for (mode, retention, copies) in [
            (5, cached_exact::Retention::Parsed, 1),
            (7, cached_exact::Retention::Semantic, 2),
        ] {
            let previous = before(|| costs(&source, mode, retention));
            let next = costs(&source, mode, retention);
            assert_eq!((previous.0, previous.2), (next.0, next.2));
            let added = current.bytes - prior.bytes;
            let removed = copies * (current.roots - prior.roots) * carriers();
            assert_eq!(next.1 + removed, previous.1 + added);
            assert_eq!(next.3 + removed, previous.3 + added);
            eprintln!(
                "carrier-dispatch {name} mode={mode} before={} after={} proof_added={added} carriers_removed={removed}",
                previous.3, next.3
            );
        }
    }
}
