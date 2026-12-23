//! The host imports of `Vec`, in the one order that both emitters declare and
//! every call site counts from [`vec_import_base`].
//!
//! [`vec_import_base`]: super::vec_import_base

use super::*;

/// Type indexes of the imports a program needs.
#[derive(Default)]
pub(super) struct VecImports {
    /// Allocate, push, read, get and drop.
    scalar: Option<[u32; 5]>,
    record_push: Option<u32>,
    set: Option<u32>,
    sort: bool,
}

impl VecImports {
    /// Intern the types in the order that Web modules have always had.
    pub(super) fn select(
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
            sort: crate::vec_ops::resolved_program_uses_sort(program),
        }
    }

    /// The types of the length and element reads of scalar vectors.
    pub(super) fn read_types(&self) -> Option<[u32; 2]> {
        self.scalar.map(|[_, _, length, get, _]| [length, get])
    }

    pub(super) fn count(&self) -> u32 {
        count(
            self.scalar.is_some(),
            self.set.is_some(),
            self.record_push.is_some(),
            self.sort,
        )
    }

    pub(super) fn emit(&self, program: &ResolvedProgram, imports: &mut Vec<u8>) {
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
        if self.sort {
            import("spx_vec_sort_v3", read);
        }
    }
}

const fn count(scalar: bool, extended: bool, record: bool, sort: bool) -> u32 {
    scalar as u32 * VEC_IMPORT_COUNT
        + extended as u32 * EXTENDED_VEC_IMPORT_COUNT
        + record as u32 * RECORD_VEC_IMPORT_COUNT
        + sort as u32
}

/// How many `Vec` imports precede those of the iterators and `Box`.
pub(super) fn program_count(program: &ResolvedProgram) -> u32 {
    count(
        super::super::program_uses_vec(program),
        super::super::vec_ops::program_uses_extended_vec(program),
        super::super::vec_ops::program_uses_record_vec(program),
        crate::vec_ops::resolved_program_uses_sort(program),
    )
}

/// Whether `program` needs a `Vec` import beyond the ones here: elements that
/// own memory, their iterators, or operations on the fields of a record.
pub(crate) fn program_uses_owned_vec(program: &ResolvedProgram) -> bool {
    crate::vec_ops::resolved_program_uses_owned_payload(program)
        || super::super::vec_ops::program_uses_owned_leaf_vec(program)
        || super::super::vec_ops::program_uses_record_vec(program)
        || crate::iterator_ops::resolved_program_uses_record_iterator(program)
        || crate::vec_ops::field_update::uses(program)
        || vec_owned_leaf::binds_record_keys(program)
}
