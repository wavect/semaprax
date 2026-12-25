//! The host imports of `Vec`, its iterators and `Box`, in the one order that both
//! emitters declare and every call site counts from [`vec_import_base`].
//!
//! [`vec_import_base`]: super::vec_import_base

use super::*;

/// Every import for a value that owns a host handle. The imports for vectors
/// with owned leaves come later in a Web module than in a test module, so the
/// emitters place them on their own.
#[derive(Default)]
pub(super) struct OwnerImports {
    vectors: VecImports,
    /// Into, next and drop of `Iter<Bytes>`.
    bytes_iterator: Option<[u32; 3]>,
    /// Into, next and drop of the iterator of two-`Bytes` records.
    record_iterator: Option<[u32; 3]>,
    /// New, read and drop.
    boxes: Option<[u32; 3]>,
    leaves: Option<vec_owned_leaf::Imports>,
}

impl OwnerImports {
    /// Intern the types in the order that Web modules have always had.
    pub(super) fn select(
        program: &ResolvedProgram,
        types: &mut Vec<Signature>,
        indexes: &mut HashMap<Signature, u32>,
    ) -> Self {
        let vectors = VecImports::select(program, types, indexes);
        let uses_leaves = super::super::vec_ops::program_uses_owned_leaf_vec(program)
            || vec_owned_leaf::binds_record_keys(program);
        let leaves = vec_owned_leaf::import_types(program, uses_leaves, types, indexes);
        let bytes = crate::iterator_ops::resolved_program_uses_owned_iterator(program);
        let records = crate::iterator_ops::resolved_program_uses_record_iterator(program);
        let (into, next, drop, record_next) =
            iterator_ops::intern_import_types(bytes, records, types, indexes);
        let iterator = |used: bool, next: Option<u32>| match (into, next, drop) {
            (Some(into), Some(next), Some(drop)) if used => Some([into, next, drop]),
            _ => None,
        };
        let boxes = super::super::program_uses_box(program).then(|| {
            [
                (vec![I32, I64], vec![I64]),
                (vec![I64, I32], vec![I64]),
                (vec![I64], Vec::new()),
            ]
            .map(|(params, results)| intern_type(Signature { params, results }, types, indexes))
        });
        Self {
            vectors,
            bytes_iterator: iterator(bytes, next),
            record_iterator: iterator(records, record_next),
            boxes,
            leaves,
        }
    }

    /// The imports of [`OwnerImports::emit`].
    pub(super) fn count(&self) -> u32 {
        self.vectors.count()
            + u32::from(self.bytes_iterator.is_some()) * OWNED_ITER_IMPORT_COUNT
            + iterator_ops::record_import_count(self.record_iterator.is_some())
            + u32::from(self.boxes.is_some()) * BOX_IMPORT_COUNT
    }

    pub(super) fn leaf_count(&self) -> u32 {
        self.leaves
            .as_ref()
            .map_or(0, vec_owned_leaf::Imports::count)
    }

    pub(super) fn emit(&self, program: &ResolvedProgram, imports: &mut Vec<u8>) {
        self.vectors.emit(program, imports);
        for (names, types) in [
            (iterator_ops::owned_import_names(), self.bytes_iterator),
            (iterator_ops::record_import_names(), self.record_iterator),
        ] {
            for (name, ty) in names.into_iter().zip(types.into_iter().flatten()) {
                function_import(imports, "env", name, ty);
            }
        }
        if let Some([new, read, drop]) = self.boxes {
            let names = box_ops::import_names(program);
            for (name, ty) in names.into_iter().zip([new, read, read, drop]) {
                function_import(imports, "env", name, ty);
            }
        }
    }

    pub(super) fn emit_leaves(&self, imports: &mut Vec<u8>) {
        if let Some(leaves) = &self.leaves {
            vec_owned_leaf::emit_imports(imports, leaves);
        }
    }
}

/// Type indexes of the `Vec` imports a program needs.
#[derive(Default)]
pub(super) struct VecImports {
    /// Allocate, push, read, get and drop.
    scalar: Option<[u32; 5]>,
    record_push: Option<u32>,
    set: Option<u32>,
    pop: bool,
    sort: bool,
}

impl VecImports {
    fn select(
        program: &ResolvedProgram,
        types: &mut Vec<Signature>,
        indexes: &mut HashMap<Signature, u32>,
    ) -> Self {
        let mut intern = |params: &[u8], results: &[u8]| {
            let signature = Signature {
                params: params.to_vec(),
                results: results.to_vec(),
            };
            intern_type(signature, types, indexes)
        };
        Self {
            scalar: super::super::program_uses_vec(program).then(|| {
                [
                    intern(&[I32, I64], &[I64]),
                    intern(&[I64, I32, I64], &[I64]),
                    intern(&[I64, I32], &[I64]),
                    intern(&[I64, I32, I64], &[I64]),
                    intern(&[I64], &[]),
                ]
            }),
            record_push: super::super::vec_ops::program_uses_record_vec(program)
                .then(|| intern(&[I64, I32, I64, I64, I64], &[I64])),
            set: super::super::vec_ops::program_uses_extended_vec(program)
                .then(|| intern(&[I64, I32, I64, I64], &[I64])),
            pop: crate::vec_ops::pop::resolved_uses(program),
            sort: crate::vec_ops::resolved_program_uses_sort(program),
        }
    }

    pub(super) fn count(&self) -> u32 {
        count(
            self.scalar.is_some(),
            self.set.is_some(),
            self.record_push.is_some(),
            self.pop,
            self.sort,
        )
    }

    fn emit(&self, program: &ResolvedProgram, imports: &mut Vec<u8>) {
        let Some([alloc, push, read, get, drop]) = self.scalar else {
            return;
        };
        let names = vec_owned_payload::import_names(program);
        let mut import = |name, ty| function_import(imports, "env", name, ty);
        for (name, ty) in names.into_iter().zip([alloc, push, read, read, get, drop]) {
            import(name, ty);
        }
        if let Some(set) = self.set {
            import(names[6], push);
            import(names[7], set);
            import(names[8], read);
        }
        if let Some(push) = self.record_push {
            import(vec_record_payload::RECORD_PUSH_IMPORT, push);
        }
        if self.pop {
            import("spx_vec_pop_v1", get);
        }
        if self.sort {
            import("spx_vec_sort_v3", read);
        }
    }
}

const fn count(scalar: bool, extended: bool, record: bool, pop: bool, sort: bool) -> u32 {
    scalar as u32 * VEC_IMPORT_COUNT
        + extended as u32 * EXTENDED_VEC_IMPORT_COUNT
        + record as u32 * RECORD_VEC_IMPORT_COUNT
        + pop as u32
        + sort as u32
}

/// Where the import of `vec_pop` is, after [`vec_import_base`]: only that of
/// the sort comes later.
///
/// [`vec_import_base`]: super::vec_import_base
pub(super) fn pop_offset(program: &ResolvedProgram) -> u32 {
    program_count(program) - 1 - u32::from(crate::vec_ops::resolved_program_uses_sort(program))
}

/// How many `Vec` imports precede those of the iterators and `Box`.
pub(super) fn program_count(program: &ResolvedProgram) -> u32 {
    count(
        super::super::program_uses_vec(program),
        super::super::vec_ops::program_uses_extended_vec(program),
        super::super::vec_ops::program_uses_record_vec(program),
        crate::vec_ops::pop::resolved_uses(program),
        crate::vec_ops::resolved_program_uses_sort(program),
    )
}
