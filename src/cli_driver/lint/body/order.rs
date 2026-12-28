//! Schedule the body checks in the order of the original sorted scans (#3086).
//! Both the shared evaluation limit and each file's path limit depend on it.
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Node<'a> {
    remaining: usize,
    callers: Vec<&'a str>,
}

/// One row per function, with distinct known callees. A cycle and every
/// function that needs it stay blocked, even after other dependencies finish.
pub(crate) fn schedule<'a>(
    graph: impl IntoIterator<Item = (&'a str, BTreeSet<&'a str>)>,
) -> Vec<(&'a str, bool)> {
    ordered(graph, || {})
}

/// Each function gets one initial readiness check. After that only completing
/// one of its dependencies can make it ready. The observer counts exactly
/// these checks, independent of the tree operations used to find each node.
fn ordered<'a>(
    graph: impl IntoIterator<Item = (&'a str, BTreeSet<&'a str>)>,
    mut visit: impl FnMut(),
) -> Vec<(&'a str, bool)> {
    let mut nodes = BTreeMap::<&str, Node<'a>>::new();
    let mut ready = BTreeSet::new();
    for (id, calls) in graph {
        nodes.entry(id).or_default().remaining = calls.len();
        visit();
        if calls.is_empty() {
            ready.insert((0usize, id, false));
        }
        for callee in calls {
            nodes.entry(callee).or_default().callers.push(id);
        }
    }

    let mut order = Vec::with_capacity(nodes.len());
    while let Some((pass, id, calls)) = ready.pop_first() {
        order.push((id, calls));
        for caller in nodes.remove(id).unwrap().callers {
            let node = nodes.get_mut(caller).unwrap();
            node.remaining -= 1;
            visit();
            if node.remaining == 0 {
                // This was the final dependency. A later name still gets
                // its turn in this scan. An earlier name has already missed
                // it and must wait for the next scan, even if ready now.
                ready.insert((pass + usize::from(caller < id), caller, true));
            }
        }
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    type Graph<'a> = Vec<(&'a str, BTreeSet<&'a str>)>;

    /// The original `callees_first` scan, retained as the order oracle.
    fn scanned<'a>(mut waiting: Graph<'a>) -> Vec<(&'a str, bool)> {
        let mut order = Vec::new();
        let mut done = BTreeSet::new();
        loop {
            let before = order.len();
            waiting.retain(|(id, calls)| {
                let ready = calls.iter().all(|call| done.contains(call));
                if ready {
                    order.push((*id, !calls.is_empty()));
                    done.insert(*id);
                }
                !ready
            });
            if order.len() == before {
                return order;
            }
        }
    }

    #[test]
    fn diamonds_and_ties_keep_same_scan_releases_ahead_of_earlier_names() {
        let graph = vec![
            ("a", BTreeSet::from(["b", "c"])),
            ("b", BTreeSet::from(["d"])),
            ("c", BTreeSet::from(["d"])),
            ("d", BTreeSet::new()),
            ("e", BTreeSet::from(["c"])),
            ("f", BTreeSet::new()),
            ("g", BTreeSet::from(["e"])),
        ];
        let expected = [
            ("d", false),
            ("f", false),
            ("b", true),
            ("c", true),
            ("e", true),
            ("g", true),
            ("a", true),
        ];
        assert_eq!(scanned(graph.clone()), expected);
        assert_eq!(schedule(graph), expected);
    }

    #[test]
    fn recursive_components_and_their_callers_remain_blocked() {
        let graph = vec![
            ("a", BTreeSet::from(["a"])),
            ("b", BTreeSet::from(["c"])),
            ("c", BTreeSet::from(["b", "e"])),
            ("d", BTreeSet::from(["b", "e"])),
            ("e", BTreeSet::new()),
            ("f", BTreeSet::from(["e"])),
            ("g", BTreeSet::from(["d"])),
        ];
        assert_eq!(schedule(graph.clone()), scanned(graph.clone()));
        assert_eq!(schedule(graph), [("e", false), ("f", true)]);
    }

    #[test]
    fn every_directed_graph_on_up_to_four_functions_matches_the_scan() {
        let names = ["a", "b", "c", "d"];
        for n in 0..=names.len() {
            let ids = &names[..n];
            for mask in 0..(1usize << (n * n)) {
                let graph: Graph<'_> = ids
                    .iter()
                    .enumerate()
                    .map(|(i, &id)| {
                        let calls = ids
                            .iter()
                            .enumerate()
                            .filter_map(|(j, &other)| {
                                (mask & (1 << (i * n + j)) != 0).then_some(other)
                            })
                            .collect();
                        (id, calls)
                    })
                    .collect();
                assert_eq!(schedule(graph.clone()), scanned(graph), "n={n} mask={mask}");
            }
        }
    }

    #[test]
    fn reversed_chain_checks_readiness_once_per_function_and_edge() {
        const N: usize = 20_000;
        let ids: Vec<_> = (0..N).map(|i| format!("f{i:05}")).collect();
        let chain = ids.iter().enumerate().map(|(i, id)| {
            let next = ids.get(i + 1).map(String::as_str);
            (id.as_str(), next.into_iter().collect())
        });
        let mut checks = 0;
        let order = ordered(chain, || checks += 1);
        assert_eq!(checks, N + (N - 1));
        assert_eq!(order.len(), N);
        for (i, &entry) in order.iter().enumerate() {
            assert_eq!(entry, (ids[N - 1 - i].as_str(), i != 0));
        }
    }
}
