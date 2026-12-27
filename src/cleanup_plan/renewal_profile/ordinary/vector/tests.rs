use super::*;
use crate::test_allocation_observer::{measure, Metrics};

#[derive(Debug, Default, PartialEq, Eq)]
struct Bill {
    backing: usize,
    scans: usize,
    work: usize,
}

fn observed(
    program: &P,
    function: &F,
    previous: bool,
    bytes: usize,
    units: usize,
    expected: Option<Refusal>,
) -> (Bill, Metrics) {
    // Construct the independent reference outside both measured intervals.
    let sites = crate::hir::vec_loop_renewal::bindings_in(program, function);
    let mut bill = Bill::default();
    let mut work = |n| {
        bill.work += n;
        bill.work <= units
    };
    let mut backing = |n| {
        bill.backing += n;
        bill.scans += usize::from(n == branch::SCRATCH_BYTES);
        bill.backing <= bytes
    };
    let ((), heap) = measure(|| {
        let mut admission = Admission::new(&mut work, &mut backing);
        let got = Directory::build(program, function, &mut admission, |entries, meter| {
            if previous {
                before::collect(program, function, entries, meter)
            } else {
                collect(program, function, entries, meter)
            }
        });
        if let Some(reason) = expected {
            assert_eq!(got.unwrap_err(), reason);
            assert!(admission.reserve(0).is_err());
            assert!(admission.units(0).is_err());
        } else {
            let directory = got.unwrap();
            assert_eq!(directory.entries.len(), sites.len());
            for entry in &directory.entries {
                assert_eq!(entry.family, Family::Vec);
                assert_eq!(entry.families, Family::Vec.bit());
                assert!(std::ptr::eq(entry.binding, sites[entry.at]));
            }
        }
    });
    assert!(!heap.invalid);
    assert_eq!(heap.live, 0);
    (bill, heap)
}

// In these specimens only the assignment to "skipped" can lose a scan.
// Re-run the exact pointer search and count its actual work independently.
fn skipped_work(function: &F) -> (usize, usize) {
    let (mut sites, mut work) = (0, 0);
    crate::hir::function_value::walk(function, |expr| {
        if let K::Block { statements, .. } = &expr.kind {
            for statement in statements {
                if let S::Assign { binding, value, .. } = statement {
                    if binding.name == "skipped" {
                        sites += 1;
                        assert!(!branch::renews(function, binding, value, &mut |n| {
                            work += n;
                            Ok::<_, ()>(())
                        })
                        .unwrap());
                    }
                }
            }
        }
    });
    (sites, work)
}

fn compare_routes(name: &str, body: &str, skipped: usize, kept: usize, emitted: usize) {
    let source = format!(
        r#"module scope_probe;
@id("main") fn main()->i64 {{ {body} 0 }}"#
    );
    let parsed = crate::check(&source, "scope-probe.spx").unwrap();
    let program = crate::hir::resolve(&parsed).unwrap();
    crate::hir::validate(&program).unwrap();
    let f = &program.functions[0];
    if name == "lexical-condition" {
        let K::Block { statements, .. } = &f.body.kind else {
            panic!("loop block")
        };
        assert!(statements
            .iter()
            .any(|s| matches!(s, S::LexicalWhile { .. })));
    }
    if name == "consuming" {
        assert_eq!(f.cleanup_plan.schema, "semaprax.cleanup-plan.v12");
    }
    assert_eq!(
        crate::hir::vec_loop_renewal::bindings_in(&program, f).len(),
        emitted
    );
    let (sites, work) = skipped_work(f);
    assert_eq!(sites, skipped);
    assert_eq!(work > 0, skipped > 0);
    let run = |before, b, w, why| observed(&program, f, before, b, w, why);
    let (old, old_heap) = run(true, usize::MAX, usize::MAX, None);
    let (new, heap) = run(false, usize::MAX, usize::MAX, None);
    assert_eq!(old.scans, skipped + kept);
    assert_eq!(new.scans, kept);
    assert_eq!(old.backing, new.backing + skipped * branch::SCRATCH_BYTES);
    assert_eq!(old.work, new.work + work);
    // The branch frames are stack arrays, not heap savings.
    assert_eq!(old_heap, heap);
    assert!(heap.allocated > 0);
    for (before, bill) in [(true, &old), (false, &new)] {
        let (exact, physical) = run(before, bill.backing, bill.work, None);
        assert_eq!(&exact, bill);
        assert_eq!(physical, heap);
        run(before, bill.backing - 1, bill.work, Some(Refusal::Backing));
        run(before, bill.backing, bill.work - 1, Some(Refusal::Work));
    }
    eprintln!("OPT3415 {name} before={old:?} after={new:?} heap={heap:?}");
}

#[test]
fn branch_scratch_inside_consuming_loops_and_conditions() {
    compare_routes(
        "consuming",
        r#"
 let values=vec_push<i64>(vec_with_capacity<i64>(1usize),1);
 let mut skipped=vec_with_capacity<i64>(1usize);
 for own item in vec_into_iter<i64>(values) {
   if item==1 {skipped=vec_push<i64>(skipped,item);0}else{0};0
 }"#,
        1,
        0,
        0,
    );
    let condition = r#"
 while {
   let mut skipped=vec_with_capacity<i64>(1usize);
   if true {skipped=vec_push<i64>(skipped,1);0}else{0};false
 } "#;
    compare_routes("condition", &format!("{condition}{{ 0 }}"), 1, 0, 0);
    compare_routes(
        "lexical-condition",
        &format!("{condition}{{ if true {{ break; }}; 0 }}"),
        1,
        0,
        0,
    );
}

#[test]
fn branch_scratch_nested_ordinary_and_outside_join_are_preserved() {
    compare_routes(
        "nested",
        r#"
 let values=vec_push<i64>(vec_with_capacity<i64>(1usize),1);
 for own item in vec_into_iter<i64>(values) {
   let mut inner=vec_with_capacity<i64>(1usize);
   let mut i=0;
   while i<1 {
     if item==1 {inner=vec_push<i64>(inner,item);0}else{0};
     i=i+1;0
   }
   0
 }"#,
        0,
        0,
        1,
    );
    compare_routes(
        "outside",
        r#"
 let mut v=vec_with_capacity<i64>(2usize);
 let s=vec_with_capacity<i64>(2usize);
 if vec_len<i64>(s)==0usize {v=vec_push<i64>(v,2);}"#,
        0,
        1,
        1,
    );
}
