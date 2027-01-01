//! Logical cancellation points and work budgets for one fixed binary search.
//!
//! Nodes use heap seeds: the root is 1 and the children of `s` are `2 * s` and
//! `2 * s + 1`. Each node has an ENTER point before it starts and a JOIN point
//! after its leaf or both children complete. Points are numbered from zero in
//! depth-first, left-to-right order, independent of physical scheduling.

const MAX_DEPTH: usize = 7;

/// Work bounds for a tree of height `depth`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Budget {
    /// Tree height, 0 through 7. Height zero is a single leaf.
    pub depth: usize,
    /// Number of points admitted globally. Values above the total never expire.
    pub points: usize,
    /// Optional `(seed, points)` bound, counted from that subtree's ENTER point.
    /// It may be at most the subtree length, which never expires.
    pub child: Option<(usize, usize)>,
}

/// The authority that selected a cancellation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reason {
    /// The global budget expired.
    Parent,
    /// The tighter budget on the subtree at this seed expired.
    Child(usize),
    /// The host requested cancellation.
    External,
}

impl Budget {
    /// Returns the first refused ordinal and the bound that selects it.
    ///
    /// A cutoff equal to [`Self::total`] means no budget expires; its reason is
    /// then `Parent`. Equal parent and child cutoffs also select `Parent`.
    /// An invalid depth, child seed or child bound returns `None`.
    pub fn effective(&self) -> Option<(usize, Reason)> {
        let parent = (self.points.min(self.total()?), Reason::Parent);
        let Some((seed, limit)) = self.child else {
            return Some(parent);
        };
        let (start, length) = self.subtree(seed)?;
        if limit > length {
            return None;
        }
        // A subtree that completes exactly on its bound has not expired, so it
        // must not cancel the first point after the subtree.
        if limit < length && start + limit < parent.0 {
            return Some((start + limit, Reason::Child(seed)));
        }
        Some(parent)
    }

    /// Returns the number of points in the tree, or `None` for an invalid depth.
    pub fn total(&self) -> Option<usize> {
        (self.depth <= MAX_DEPTH).then(|| span(self.depth))
    }

    /// Returns the heap seed at `point` and whether it is a JOIN (`true`) or an
    /// ENTER (`false`). An invalid depth or a point past the end returns `None`.
    pub fn locate(&self, point: usize) -> Option<(usize, bool)> {
        if point >= self.total()? {
            return None;
        }
        let (mut seed, mut height, mut offset) = (1, self.depth, point);
        loop {
            if offset == 0 {
                return Some((seed, false));
            }
            if offset == span(height) - 1 {
                return Some((seed, true));
            }
            // An interior offset exists only above a leaf, so height is nonzero.
            height -= 1;
            offset -= 1;
            seed *= 2;
            if offset >= span(height) {
                offset -= span(height);
                seed += 1;
            }
        }
    }

    /// Returns the ENTER ordinal and point count of the subtree at `seed`.
    fn subtree(&self, seed: usize) -> Option<(usize, usize)> {
        self.total()?;
        let level = seed.checked_ilog2()? as usize;
        let height = self.depth.checked_sub(level)?;
        // The bits below the leading one spell the path from the root.
        let start = (0..level).rev().fold(0, |start, bit| {
            let right = (seed >> bit) & 1;
            start + 1 + right * span(height + bit)
        });
        Some((start, span(height)))
    }
}

/// Points in a subtree of an already validated height.
fn span(height: usize) -> usize {
    2 * ((1 << (height + 1)) - 1)
}

#[cfg(test)]
mod tests {
    use super::{Budget, Reason};

    fn budget(depth: usize, points: usize, child: Option<(usize, usize)>) -> Budget {
        Budget {
            depth,
            points,
            child,
        }
    }

    fn visit(seed: usize, height: usize, order: &mut Vec<(usize, bool)>) {
        order.push((seed, false));
        if height > 0 {
            visit(seed * 2, height - 1, order);
            visit(seed * 2 + 1, height - 1, order);
        }
        order.push((seed, true));
    }

    #[test]
    fn locate_matches_recursive_order_at_every_depth() {
        for depth in 0..=7 {
            let mut order = Vec::new();
            visit(1, depth, &mut order);
            let tree = budget(depth, 0, None);
            assert_eq!(tree.total(), Some(order.len()));
            for (point, expected) in order.iter().enumerate() {
                assert_eq!(tree.locate(point), Some(*expected));
            }
            assert_eq!(tree.locate(order.len()), None);
            assert_eq!(tree.locate(usize::MAX), None);
        }
    }

    #[test]
    fn height_one_order_is_explicit() {
        let order: Vec<_> = (0..6)
            .filter_map(|point| budget(1, 0, None).locate(point))
            .collect();
        assert_eq!(
            order,
            [
                (1, false),
                (2, false),
                (2, true),
                (3, false),
                (3, true),
                (1, true),
            ]
        );
    }

    #[test]
    fn subtree_spans_run_from_enter_through_join() {
        for depth in 0..=7 {
            let tree = budget(depth, 0, None);
            for seed in 1..1 << (depth + 1) {
                let (start, length) = tree.subtree(seed).unwrap();
                assert_eq!(tree.locate(start), Some((seed, false)));
                assert_eq!(tree.locate(start + length - 1), Some((seed, true)));
            }
        }
    }

    #[test]
    fn parent_cutoff_is_clamped_to_the_total() {
        for (points, cutoff) in [(0, 0), (13, 13), (14, 14), (15, 14), (usize::MAX, 14)] {
            assert_eq!(
                budget(2, points, None).effective(),
                Some((cutoff, Reason::Parent))
            );
        }
    }

    #[test]
    fn first_bound_wins_and_a_tie_selects_the_parent() {
        // At height two, seed 3 covers ordinals 7 through 12.
        let child = |points, limit| budget(2, points, Some((3, limit))).effective();
        assert_eq!(child(14, 0), Some((7, Reason::Child(3))));
        assert_eq!(child(14, 5), Some((12, Reason::Child(3))));
        assert_eq!(child(10, 2), Some((9, Reason::Child(3))));
        assert_eq!(child(9, 2), Some((9, Reason::Parent)));
        assert_eq!(child(8, 2), Some((8, Reason::Parent)));
    }

    #[test]
    fn a_child_completing_on_its_bound_does_not_expire() {
        assert_eq!(
            budget(2, 14, Some((3, 6))).effective(),
            Some((14, Reason::Parent))
        );
        assert_eq!(
            budget(0, 2, Some((1, 2))).effective(),
            Some((2, Reason::Parent))
        );
    }

    #[test]
    fn invalid_bounds_fail_closed() {
        for depth in [8, 63, 64, usize::MAX] {
            let tree = budget(depth, 1, Some((1, 0)));
            assert_eq!(tree.total(), None);
            assert_eq!(tree.locate(0), None);
            assert_eq!(tree.effective(), None);
        }
        for child in [(0, 0), (8, 0), (usize::MAX, 0), (3, 7), (3, usize::MAX)] {
            assert_eq!(budget(2, 14, Some(child)).effective(), None);
        }
    }
}
