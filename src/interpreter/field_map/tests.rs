use super::*;
use std::collections::BTreeMap;

fn id(name: &str) -> DeclarationId {
    DeclarationId::new(name)
}

/// Every operation answers as the tree does, in the order of the identities.
#[test]
fn the_map_has_the_order_and_the_answers_of_a_tree() {
    let (mut map, mut tree) = (FieldMap::with_capacity(3), BTreeMap::new());
    for (number, name) in ["r.b", "r.c", "r.a", "r.b", "r.d"].into_iter().enumerate() {
        let number = number as i64;
        assert_eq!(
            map.insert(id(name), Value::Int(number)),
            tree.insert(id(name), Value::Int(number))
        );
    }
    assert!(map.iter().eq(tree.iter()));
    assert!(map.values().eq(tree.values()));
    assert_eq!(format!("{map:?}"), format!("{tree:?}"));
    assert_eq!(map.get("r.b"), tree.get("r.b"));
    assert_eq!(map[&id("r.a")], tree[&id("r.a")]);
    assert!(map.get("r.x").is_none() && !map.contains_key("r.x"));
    *map.get_mut("r.c").unwrap() = Value::Int(9);
    assert_eq!(map.remove("r.c"), Some(Value::Int(9)));
    assert_eq!(map.remove("r.c"), None);
    tree.remove("r.c");
    assert_eq!(map.pop_first(), tree.pop_first());
    assert_eq!(map.len(), tree.len());
    assert!(map.into_values().eq(tree.into_values()));
}

/// Rows of one record are held by the thousand.
#[test]
fn a_map_takes_only_the_room_it_is_asked_for() {
    let mut map = FieldMap::with_capacity(3);
    for name in ["r.a", "r.b", "r.c"] {
        map.insert(id(name), Value::Int(1));
    }
    assert_eq!(map.0.capacity(), 3);
}

/// Each element of a vector and each field of a row takes the room of the
/// largest value.
#[test]
#[cfg(target_pointer_width = "64")]
fn a_value_stays_small() {
    assert!(std::mem::size_of::<Value>() <= 96);
}
