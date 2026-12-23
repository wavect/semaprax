//! Allocation-free ordered reads over both private checkpoints and old maps.
use super::*;
pub(in crate::hir::validation) struct TreeIter<'a> {
    stack: [Option<&'a tree::Node>; 2 * usize::BITS as usize],
    len: usize,
}
impl<'a> TreeIter<'a> {
    fn descend(&mut self, mut node: Option<&'a tree::Node>) {
        while let Some(current) = node {
            assert!(self.len < self.stack.len(), "private AVL scope depth");
            self.stack[self.len] = Some(current);
            self.len += 1;
            node = current.left.as_deref();
        }
    }
    pub(super) fn new(root: Option<&'a tree::Node>) -> Self {
        let mut iter = Self {
            stack: [None; 2 * usize::BITS as usize],
            len: 0,
        };
        iter.descend(root);
        iter
    }
}
impl<'a> Iterator for TreeIter<'a> {
    type Item = (&'a ValueId, &'a ValidationBinding);
    fn next(&mut self) -> Option<Self::Item> {
        self.len = self.len.checked_sub(1)?;
        let current = self.stack[self.len].take().unwrap();
        self.descend(current.right.as_deref());
        Some((&current.key, &current.value))
    }
}
// The private AVL walk retains at most 2 * usize::BITS borrowed node slots.
// This cursor costs 1040 bytes on 64-bit hosts; boxing adds an allocation to
// every ordered scope read and changes the checkpoint reservation contract.
#[expect(
    clippy::large_enum_variant,
    reason = "bounded inline borrowed AVL cursor preserves allocation-free ordered scope reads"
)]
pub(in crate::hir::validation) enum Entries<'a> {
    Old(std::collections::btree_map::Iter<'a, ValueId, ValidationBinding>),
    Checkpoint(TreeIter<'a>),
}
impl<'a> Iterator for Entries<'a> {
    type Item = (&'a ValueId, &'a ValidationBinding);
    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Old(iter) => iter.next(),
            Self::Checkpoint(iter) => iter.next(),
        }
    }
}
pub(in crate::hir::validation) struct Keys<'a>(pub(in crate::hir::validation) Entries<'a>);
impl<'a> Iterator for Keys<'a> {
    type Item = &'a ValueId;
    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|(id, _)| id)
    }
}
pub(in crate::hir::validation) struct Values<'a>(pub(in crate::hir::validation) Entries<'a>);
impl<'a> Iterator for Values<'a> {
    type Item = &'a ValidationBinding;
    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|(_, value)| value)
    }
}
pub(in crate::hir::validation) trait Read {
    fn get(&self, id: &ValueId) -> Option<&ValidationBinding>;
    fn len(&self) -> usize;
    fn iter(&self) -> Entries<'_>;
    /// The persistent tree behind this scope, if it has one.
    fn checkpoint(&self) -> Option<&Scope> {
        None
    }
    fn contains_key(&self, id: &ValueId) -> bool {
        self.get(id).is_some()
    }
    fn keys(&self) -> Keys<'_> {
        Keys(self.iter())
    }
    fn values(&self) -> Values<'_> {
        Values(self.iter())
    }
}
impl Read for BTreeMap<ValueId, ValidationBinding> {
    fn get(&self, id: &ValueId) -> Option<&ValidationBinding> {
        BTreeMap::get(self, id)
    }
    fn len(&self) -> usize {
        BTreeMap::len(self)
    }
    fn iter(&self) -> Entries<'_> {
        Entries::Old(BTreeMap::iter(self))
    }
}
impl Read for Scope {
    fn get(&self, id: &ValueId) -> Option<&ValidationBinding> {
        tree::get(self.root.as_deref(), id)
    }
    fn len(&self) -> usize {
        self.root.as_ref().map_or(0, |node| node.count)
    }
    fn iter(&self) -> Entries<'_> {
        Entries::Checkpoint(TreeIter::new(self.root.as_deref()))
    }
    fn checkpoint(&self) -> Option<&Scope> {
        Some(self)
    }
}

pub(in crate::hir::validation) enum Target<'a> {
    Map(&'a mut BTreeMap<ValueId, ValidationBinding>),
    Checkpoint(&'a mut Scope),
}
pub(in crate::hir::validation) trait Write: Read {
    fn publication_target(&mut self) -> Target<'_>;
    fn get_mut(&mut self, id: &ValueId) -> Result<Option<&mut ValidationBinding>, Diagnostic>;
    fn insert(&mut self, id: ValueId, value: ValidationBinding) -> Result<(), Diagnostic>;
    fn old_mut(&mut self) -> Option<&mut BTreeMap<ValueId, ValidationBinding>> {
        None
    }
    fn take_owned(&mut self) -> Owned;
    fn replace_owned(&mut self, value: Owned);
}
impl Write for BTreeMap<ValueId, ValidationBinding> {
    fn publication_target(&mut self) -> Target<'_> {
        Target::Map(self)
    }
    fn get_mut(&mut self, id: &ValueId) -> Result<Option<&mut ValidationBinding>, Diagnostic> {
        Ok(BTreeMap::get_mut(self, id))
    }
    fn insert(&mut self, id: ValueId, value: ValidationBinding) -> Result<(), Diagnostic> {
        drop(BTreeMap::insert(self, id, value));
        Ok(())
    }
    fn old_mut(&mut self) -> Option<&mut BTreeMap<ValueId, ValidationBinding>> {
        Some(self)
    }
    fn take_owned(&mut self) -> Owned {
        Owned::Old(std::mem::take(self))
    }
    fn replace_owned(&mut self, value: Owned) {
        let Owned::Old(value) = value else {
            panic!("legacy scope backend changed")
        };
        *self = value;
    }
}
impl Write for Scope {
    fn publication_target(&mut self) -> Target<'_> {
        Target::Checkpoint(self)
    }
    fn get_mut(&mut self, id: &ValueId) -> Result<Option<&mut ValidationBinding>, Diagnostic> {
        Scope::get_mut(self, id)
    }
    fn insert(&mut self, id: ValueId, value: ValidationBinding) -> Result<(), Diagnostic> {
        Scope::insert(self, id, value)
    }
    fn take_owned(&mut self) -> Owned {
        Owned::Checkpoint(std::mem::take(self))
    }
    fn replace_owned(&mut self, value: Owned) {
        let Owned::Checkpoint(value) = value else {
            panic!("checkpoint scope backend changed")
        };
        *self = value;
    }
}
#[derive(Clone)]
pub(in crate::hir::validation) enum Owned {
    Old(BTreeMap<ValueId, ValidationBinding>),
    Checkpoint(Scope),
}
impl Read for Owned {
    fn get(&self, id: &ValueId) -> Option<&ValidationBinding> {
        match self {
            Self::Old(value) => value.get(id),
            Self::Checkpoint(value) => value.get(id),
        }
    }
    fn len(&self) -> usize {
        match self {
            Self::Old(value) => value.len(),
            Self::Checkpoint(value) => value.len(),
        }
    }
    fn iter(&self) -> Entries<'_> {
        match self {
            Self::Old(value) => Entries::Old(value.iter()),
            Self::Checkpoint(value) => value.iter(),
        }
    }
    fn checkpoint(&self) -> Option<&Scope> {
        match self {
            Self::Old(_) => None,
            Self::Checkpoint(value) => Some(value),
        }
    }
}
impl Write for Owned {
    fn publication_target(&mut self) -> Target<'_> {
        match self {
            Self::Old(value) => Target::Map(value),
            Self::Checkpoint(value) => Target::Checkpoint(value),
        }
    }
    fn get_mut(&mut self, id: &ValueId) -> Result<Option<&mut ValidationBinding>, Diagnostic> {
        match self {
            Self::Old(value) => Ok(value.get_mut(id)),
            Self::Checkpoint(value) => value.get_mut(id),
        }
    }
    fn insert(&mut self, id: ValueId, binding: ValidationBinding) -> Result<(), Diagnostic> {
        match self {
            Self::Old(value) => {
                drop(value.insert(id, binding));
                Ok(())
            }
            Self::Checkpoint(value) => value.insert(id, binding),
        }
    }
    fn old_mut(&mut self) -> Option<&mut BTreeMap<ValueId, ValidationBinding>> {
        match self {
            Self::Old(value) => Some(value),
            Self::Checkpoint(_) => None,
        }
    }
    fn take_owned(&mut self) -> Owned {
        match self {
            Self::Old(value) => Owned::Old(std::mem::take(value)),
            Self::Checkpoint(value) => Owned::Checkpoint(std::mem::take(value)),
        }
    }
    fn replace_owned(&mut self, value: Owned) {
        *self = value;
    }
}
impl PartialEq for Owned {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().eq(other.iter())
    }
}
impl Eq for Owned {}
impl std::fmt::Debug for Owned {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}
#[derive(Clone)]
pub(in crate::hir::validation) enum IdSnapshot {
    Old(Vec<ValueId>),
    Checkpoint(Scope),
}
// Keys retain the same bounded borrowed cursor as Entries, including its
// 1040-byte 64-bit stack tradeoff, without allocating a fresh ID directory.
#[expect(
    clippy::large_enum_variant,
    reason = "bounded inline borrowed key cursor preserves allocation-free scope ID reads"
)]
pub(in crate::hir::validation) enum IdIter<'a> {
    Old(std::slice::Iter<'a, ValueId>),
    Checkpoint(Keys<'a>),
}
impl<'a> Iterator for IdIter<'a> {
    type Item = &'a ValueId;
    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Old(value) => value.next(),
            Self::Checkpoint(value) => value.next(),
        }
    }
}
pub(in crate::hir::validation) trait Ids {
    fn ids(&self) -> IdIter<'_>;
    fn checkpoint(&self) -> Option<&Scope> {
        None
    }
}
impl Ids for Vec<ValueId> {
    fn ids(&self) -> IdIter<'_> {
        IdIter::Old(self.iter())
    }
}
impl Ids for [ValueId] {
    fn ids(&self) -> IdIter<'_> {
        IdIter::Old(self.iter())
    }
}
impl Ids for IdSnapshot {
    fn ids(&self) -> IdIter<'_> {
        match self {
            Self::Old(value) => IdIter::Old(value.iter()),
            Self::Checkpoint(value) => IdIter::Checkpoint(value.keys()),
        }
    }
    fn checkpoint(&self) -> Option<&Scope> {
        match self {
            Self::Old(_) => None,
            Self::Checkpoint(value) => Some(value),
        }
    }
}
/// The IDs a join has to look at, in order. A subtree that the joined scopes
/// still share with the scope before the branches holds equal bindings, and a
/// settled one also has no place to normalize, so the join leaves it as it is.
#[expect(
    clippy::large_enum_variant,
    reason = "bounded inline borrowed AVL cursor preserves allocation-free scope joins"
)]
pub(in crate::hir::validation) enum ChangedIds<'a> {
    All(IdIter<'a>),
    Changed(TreeIter<'a>, [&'a Scope; 2]),
}
impl<'a> ChangedIds<'a> {
    pub(super) fn new(target: &dyn Write, ids: &'a dyn Ids, joined: [&'a dyn Read; 2]) -> Self {
        let before = target.checkpoint().and_then(|scope| scope.root.as_ref());
        match (ids.checkpoint(), joined.map(|scope| scope.checkpoint())) {
            (Some(ids), [Some(left), Some(right)])
                if ids
                    .root
                    .as_ref()
                    .zip(before)
                    .is_some_and(|(ids, before)| Rc::ptr_eq(ids, before)) =>
            {
                let mut iter = TreeIter {
                    stack: [None; 2 * usize::BITS as usize],
                    len: 0,
                };
                let joined = [left, right];
                descend_changed(&mut iter, ids.root.as_deref(), &joined);
                Self::Changed(iter, joined)
            }
            _ => Self::All(ids.ids()),
        }
    }
}
fn descend_changed<'a>(
    iter: &mut TreeIter<'a>,
    mut node: Option<&'a tree::Node>,
    joined: &[&Scope; 2],
) {
    while let Some(current) = node {
        let shared = current.settled
            && joined.iter().all(|scope| {
                tree::node(scope.root.as_deref(), &current.key)
                    .is_some_and(|other| std::ptr::eq(other, current))
            });
        if shared {
            return;
        }
        assert!(iter.len < iter.stack.len(), "private AVL scope depth");
        iter.stack[iter.len] = Some(current);
        iter.len += 1;
        node = current.left.as_deref();
    }
}
impl<'a> Iterator for ChangedIds<'a> {
    type Item = &'a ValueId;
    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::All(ids) => ids.next(),
            Self::Changed(iter, joined) => {
                iter.len = iter.len.checked_sub(1)?;
                let current = iter.stack[iter.len].take().unwrap();
                descend_changed(iter, current.right.as_deref(), joined);
                Some(&current.key)
            }
        }
    }
}
impl Scope {
    pub(in crate::hir::validation) fn ids(&self) -> IdSnapshot {
        IdSnapshot::Checkpoint(self.clone())
    }
}
impl Owned {
    pub(in crate::hir::validation) fn ids(&self) -> IdSnapshot {
        match self {
            Self::Old(value) => IdSnapshot::Old(value.keys().cloned().collect()),
            Self::Checkpoint(value) => value.ids(),
        }
    }
}
