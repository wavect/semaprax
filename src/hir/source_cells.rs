//! The source functions of one resolution, found by stable identity.
use crate::ast::program_source::FunctionCell;
use crate::ast::program_source::FunctionRef;
use std::borrow::Cow;
use std::cell::OnceCell;

/// Below this many functions a linear search costs less than an index.
const MINIMUM: usize = 64;

/// Borrowed or owned cells with an order by identity. The cells never change
/// after construction, so the order, built at the first lookup, stays exact.
pub(super) struct SourceCells<'v, 'a> {
    cells: Cow<'v, [FunctionCell<'a>]>,
    ordinals: OnceCell<Vec<usize>>,
}
impl<'a> From<Vec<FunctionCell<'a>>> for SourceCells<'_, 'a> {
    fn from(cells: Vec<FunctionCell<'a>>) -> Self {
        Self {
            cells: Cow::Owned(cells),
            ordinals: OnceCell::new(),
        }
    }
}
impl<'v, 'a> From<&'v [FunctionCell<'a>]> for SourceCells<'v, 'a> {
    fn from(cells: &'v [FunctionCell<'a>]) -> Self {
        Self {
            cells: Cow::Borrowed(cells),
            ordinals: OnceCell::new(),
        }
    }
}
impl<'a> std::ops::Deref for SourceCells<'_, 'a> {
    type Target = [FunctionCell<'a>];
    fn deref(&self) -> &Self::Target {
        &self.cells
    }
}

impl<'p> super::Resolver<'_, 'p> {
    /// Every source function with this identity, in source order. The first one
    /// is what a linear search for the identity finds.
    pub(super) fn source_functions_with_id<'i, 's: 'i>(
        &'s self,
        id: &'i str,
    ) -> impl Iterator<Item = &'s FunctionRef<'p>> + 'i {
        let functions = &self.function_cells[..self.program.functions().len()];
        let identity = |at: usize| functions[at].1.payload().stable_id.as_str();
        let ordinals = (functions.len() >= MINIMUM).then(|| {
            self.function_cells.ordinals.get_or_init(|| {
                let mut ordinals = (0..functions.len()).collect::<Vec<_>>();
                ordinals.sort_by(|left, right| identity(*left).cmp(identity(*right)));
                ordinals
            })
        });
        let start = ordinals.map_or(0, |ordinals| {
            crate::program_scope::count(ordinals.len().ilog2() as usize + 1);
            ordinals.partition_point(|at| identity(*at) < id)
        });
        (start..functions.len())
            .map(move |at| &functions[ordinals.map_or(at, |ordinals| ordinals[at])].1)
            .inspect(|_| crate::program_scope::count(1))
            .take_while(move |function| ordinals.is_none() || function.payload().stable_id == id)
            .filter(move |function| function.payload().stable_id == id)
    }
}
