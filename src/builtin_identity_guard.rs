//! Compare guarded catalogues with the original first-match scans.
use crate::{box_ops, environment_ops, filesystem_ops, iterator_ops, list_ops, map_ops};

fn compare<T: Copy + Eq + std::fmt::Debug>(
    catalog: &[T],
    identity: fn(T) -> &'static str,
    lookup: fn(&str) -> Option<T>,
) {
    let check = |candidate: &str| {
        let expected = catalog
            .iter()
            .copied()
            .find(|&op| identity(op) == candidate);
        assert_eq!(lookup(candidate), expected, "{candidate}");
    };
    for &op in catalog {
        let id = identity(op);
        assert_eq!(lookup(id), Some(op), "{id}");
        check(&format!("{id}x"));
        check(&format!("x{id}"));
        check(&id.to_ascii_uppercase());
        for (i, _) in id.char_indices() {
            check(&id[..i]);
        }
    }
    for id in [
        "",
        "app.main",
        "core.other",
        "core",
        "core.host.",
        "\u{10ffff}",
    ] {
        check(id);
    }
}

#[test]
fn collections() {
    compare(&map_ops::MapOp::ALL, |op| op.id(), map_ops::by_id);
    compare(&list_ops::ALL, |op| op.id(), list_ops::by_id);
    compare(&iterator_ops::ALL, |op| op.id(), iterator_ops::by_id);
    compare(&box_ops::ALL, |op| op.id(), box_ops::by_id);
}

#[test]
fn host_operations() {
    compare(
        &filesystem_ops::OPERATIONS,
        filesystem_ops::id,
        filesystem_ops::by_id,
    );
    compare(
        &environment_ops::OPERATIONS,
        environment_ops::id,
        environment_ops::by_id,
    );
}
