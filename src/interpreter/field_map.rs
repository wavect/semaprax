//! The fields of a record or of a variant case, by their declared identity.
//!
//! A `BTreeMap` takes a node with room for eleven fields, however few there are.
//! The rows of a vector are held at once, so this map takes one allocation with
//! the room it is asked for. It has the order and the operations of the tree.
use super::{hir::DeclarationId, Value};
use std::borrow::Borrow;
use std::fmt;

#[derive(Default, PartialEq)]
pub(super) struct FieldMap(Vec<(DeclarationId, Value)>);

type Entry<'v> = fn(&'v (DeclarationId, Value)) -> (&'v DeclarationId, &'v Value);

fn entry(entry: &(DeclarationId, Value)) -> (&DeclarationId, &Value) {
    (&entry.0, &entry.1)
}

impl FieldMap {
    pub(super) fn new() -> Self {
        Self(Vec::new())
    }

    /// Room for exactly `fields`.
    pub(super) fn with_capacity(fields: usize) -> Self {
        Self(Vec::with_capacity(fields))
    }

    fn position<Q>(&self, field: &Q) -> Result<usize, usize>
    where
        DeclarationId: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.0
            .binary_search_by(|(id, _)| <DeclarationId as Borrow<Q>>::borrow(id).cmp(field))
    }

    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn contains_key<Q>(&self, field: &Q) -> bool
    where
        DeclarationId: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.position(field).is_ok()
    }

    pub(super) fn get<Q>(&self, field: &Q) -> Option<&Value>
    where
        DeclarationId: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        let position = self.position(field).ok()?;
        Some(&self.0[position].1)
    }

    pub(super) fn get_mut<Q>(&mut self, field: &Q) -> Option<&mut Value>
    where
        DeclarationId: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        let position = self.position(field).ok()?;
        Some(&mut self.0[position].1)
    }

    /// The value that `field` had before.
    pub(super) fn insert(&mut self, field: DeclarationId, value: Value) -> Option<Value> {
        match self.position(&field) {
            Ok(position) => Some(std::mem::replace(&mut self.0[position].1, value)),
            Err(position) => {
                self.0.insert(position, (field, value));
                None
            }
        }
    }

    pub(super) fn remove<Q>(&mut self, field: &Q) -> Option<Value>
    where
        DeclarationId: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        let position = self.position(field).ok()?;
        Some(self.0.remove(position).1)
    }

    pub(super) fn pop_first(&mut self) -> Option<(DeclarationId, Value)> {
        (!self.0.is_empty()).then(|| self.0.remove(0))
    }

    pub(super) fn iter(
        &self,
    ) -> std::iter::Map<std::slice::Iter<'_, (DeclarationId, Value)>, Entry<'_>> {
        self.into_iter()
    }

    pub(super) fn values(&self) -> impl ExactSizeIterator<Item = &Value> + '_ {
        self.0.iter().map(|(_, value)| value)
    }

    #[cfg(test)]
    pub(super) fn into_values(self) -> impl Iterator<Item = Value> {
        self.0.into_iter().map(|(_, value)| value)
    }
}

impl<'v> IntoIterator for &'v FieldMap {
    type Item = (&'v DeclarationId, &'v Value);
    type IntoIter = std::iter::Map<std::slice::Iter<'v, (DeclarationId, Value)>, Entry<'v>>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter().map(entry as Entry<'v>)
    }
}

impl FromIterator<(DeclarationId, Value)> for FieldMap {
    fn from_iter<I: IntoIterator<Item = (DeclarationId, Value)>>(entries: I) -> Self {
        let entries = entries.into_iter();
        let mut fields = Self::with_capacity(entries.size_hint().0);
        for (field, value) in entries {
            fields.insert(field, value);
        }
        fields
    }
}

impl<const N: usize> From<[(DeclarationId, Value); N]> for FieldMap {
    fn from(entries: [(DeclarationId, Value); N]) -> Self {
        entries.into_iter().collect()
    }
}

impl<Q> std::ops::Index<&Q> for FieldMap
where
    DeclarationId: Borrow<Q>,
    Q: Ord + ?Sized,
{
    type Output = Value;

    fn index(&self, field: &Q) -> &Value {
        self.get(field).expect("no entry found for key")
    }
}

impl fmt::Debug for FieldMap {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_map().entries(self).finish()
    }
}

#[cfg(test)]
mod tests;
