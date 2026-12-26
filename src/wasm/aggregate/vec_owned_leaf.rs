//! Private Core-Wasm carrier for directly owned String/Bytes vector leaves.
//! The old tag-10 two-Bytes carrier remains byte-for-byte on its old routes.
mod field_unique;
mod field_update;
pub(super) mod sort_keys;
use super::*;
use sha2::{Digest, Sha256};

/// Copy-record layouts are bound at construction through the sort import when
/// either explicit keys or borrowed field uniqueness will authenticate them.
pub(super) fn binds_record_keys(program: &ResolvedProgram) -> bool {
    crate::vec_ops::sort_keys::uses(program) || crate::vec_ops::field_unique::uses(program)
}

pub(super) const IMPORT_COUNT: u32 = 9;
const ROW_IMPORT_COUNT: u32 = 2;
const NEW: u32 = 0;
const PUSH: u32 = 1;
const CLONE_AT: u32 = 2;
const REPLACE: u32 = 3;
const RESERVE: u32 = 4;
const SORT: u32 = 5;
pub(super) const INTO_ITER: u32 = 6;
pub(super) const ITER_NEXT: u32 = 7;
pub(super) const ITER_DROP: u32 = 8;
const NEW_TAG: i64 = 11;

/// The descriptor type code of one nested-vector row.
const ROW_CODE: u8 = 11;

pub(super) fn is_row(ty: &ResolvedType) -> bool {
    crate::vec_ops::resolved_copy_vec(ty)
}

/// A field whose word is an owning handle rather than scalar bits.
fn owns(ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::Bytes | ResolvedType::String) || holds_words(ty)
}

/// The field of an admitted [`Descriptor`] that is a vector: of a scalar, of a
/// text, or of records of those.
fn holds_words(ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::Nominal { declaration, .. }
        if declaration.as_str() == crate::prelude::VEC_ID)
}

/// The tag of the words of such a vector. Those of a record of scalars are kept
/// as `i64`, and elements with texts as a leaf vector.
fn words_tag(program: &ResolvedProgram, ty: &ResolvedType) -> Result<i32, Diagnostic> {
    if is_row(ty) {
        vec_element_tag(&crate::vec_ops::nested::resolved_cell(ty))
    } else if crate::hir::owned_leaf_collection::owner_rows(&program.declarations, ty).is_some() {
        Ok(NEW_TAG as i32)
    } else {
        Ok(1)
    }
}

/// Each field byte is `(type_tag << 4) | physical_slot`. Type tags 1..8
/// match scalar Vec, 9 is Bytes and 10 is String. A scalar Vec in a field is
/// 11 with the tag of its scalar, or 11 for elements with texts, in the low
/// four bits, and its slot is its position; a whole row is 11 with slot 0. Zero bytes terminate a
/// descriptor shorter than eight fields. The separate identity is a digest
/// of the authored declaration and ordered field identities and types.
pub(super) struct Descriptor {
    pub(super) identity: i64,
    pub(super) shape: i64,
    pub(super) tag: i64,
    pub(super) fields: Vec<(Option<DeclarationId>, ResolvedType)>,
}

pub(super) fn descriptor(
    program: &ResolvedProgram,
    element: &ResolvedType,
) -> Result<Descriptor, Diagnostic> {
    let semantic = crate::hir::owned_leaf_collection::layout(&program.declarations, element)
        .ok_or_else(|| error("owned-leaf Vec element declaration is not admitted"))?;
    let legacy = crate::hir::owned_record_collection::is_admitted_owned_record_collection_element(
        &program.declarations,
        element,
    );
    let mut fields = Vec::new();
    if let Some(declared) = semantic.fields {
        fields.extend(
            declared
                .iter()
                .map(|field| (Some(field.id.clone()), field.ty.clone())),
        );
    } else {
        fields.push((None, element.clone()));
    }
    let mut shape = 0_u64;
    let mut digest = Sha256::new();
    digest.update(b"semaprax.wasm.owned-leaf-vec.v1\0");
    digest.update(element.identity_key().as_bytes());
    digest.update([0]);
    let legacy_fields = legacy.then(|| {
        crate::hir::owned_record_collection::owned_record_element_fields(
            &program.declarations,
            element,
        )
        .expect("admitted legacy fields")
    });
    for (position, (id, ty)) in fields.iter().enumerate() {
        let code = match ty {
            ResolvedType::Bytes => 9_u8,
            ResolvedType::String => 10,
            _ if holds_words(ty) => ROW_CODE,
            _ => u8::try_from(vec_element_tag(ty)?).map_err(|_| error("invalid Vec field tag"))?,
        };
        let slot = if let (Some(legacy), Some(id)) = (&legacy_fields, id) {
            if id == &legacy.owned[0].id {
                0
            } else if id == &legacy.owned[1].id {
                1
            } else {
                2
            }
        } else {
            position
        };
        let low = if id.is_some() && holds_words(ty) {
            usize::try_from(words_tag(program, ty)?).map_err(|_| error("invalid Vec field tag"))?
        } else {
            slot
        };
        let byte = (code << 4)
            | u8::try_from(low).map_err(|_| error("Vec field slot exceeds descriptor"))?;
        shape |= u64::from(byte) << (position * 8);
        if let Some(id) = id {
            digest.update(id.as_str().as_bytes());
        }
        digest.update([0, code]);
        digest.update(ty.identity_key().as_bytes());
        digest.update([0]);
    }
    if is_row(element) {
        // The second byte names the row's scalar; its low nibble cannot be
        // mistaken for a second field, whose type code is never zero.
        let tag = vec_element_tag(&crate::vec_ops::nested::resolved_cell(element))?;
        shape |= u64::from(tag.unsigned_abs()) << 8;
    }
    let hash = digest.finalize();
    Ok(Descriptor {
        identity: i64::from_le_bytes(hash[..8].try_into().expect("eight digest bytes")),
        shape: shape as i64,
        tag: if legacy { 10 } else { NEW_TAG },
        fields,
    })
}

pub(super) struct Imports {
    legacy: Option<[u32; IMPORT_COUNT as usize]>,
    field: Option<u32>,
    keys: Option<u32>,
    unique: Option<u32>,
    update: Option<u32>,
    rows: Option<[u32; ROW_IMPORT_COUNT as usize]>,
}

impl Imports {
    pub(super) fn count(&self) -> u32 {
        u32::from(self.legacy.is_some()) * IMPORT_COUNT
            + u32::from(self.field.is_some())
            + u32::from(self.keys.is_some())
            + u32::from(self.unique.is_some())
            + u32::from(self.update.is_some())
            + u32::from(self.rows.is_some()) * ROW_IMPORT_COUNT
    }
}

pub(super) fn import_types(
    program: &ResolvedProgram,
    enabled: bool,
    types: &mut Vec<Signature>,
    indexes: &mut HashMap<Signature, u32>,
) -> Option<Imports> {
    enabled.then(|| {
        let signatures = [
            (vec![I64, I64, I64], vec![I64]),
            (vec![I64; 11], vec![I64]),
            (vec![I64, I64, I64, I64, I32], vec![I32]),
            (vec![I64; 12], vec![I64]),
            (vec![I64, I64, I64, I64], vec![I64]),
            (vec![I64, I64, I64], vec![I64]),
            (vec![I64, I64, I64, I32], vec![I32]),
            (vec![I64, I64, I64, I64, I32], vec![I32]),
            (vec![I64, I64, I64, I64], Vec::new()),
        ];
        let legacy = super::super::vec_ops::program_uses_owned_leaf_vec(program).then(|| {
            signatures
                .map(|(params, results)| intern_type(Signature { params, results }, types, indexes))
        });
        let field = super::vec_field::uses(program).then(|| {
            intern_type(
                Signature {
                    params: vec![I64, I64, I64, I64, I64, I32],
                    results: vec![I32],
                },
                types,
                indexes,
            )
        });
        let keys = binds_record_keys(program).then(|| {
            intern_type(
                Signature {
                    params: vec![I64; 4],
                    results: vec![I64],
                },
                types,
                indexes,
            )
        });
        let unique = crate::vec_ops::field_unique::uses(program).then(|| {
            intern_type(
                Signature {
                    params: vec![I64; 4],
                    results: vec![I32],
                },
                types,
                indexes,
            )
        });
        let update = crate::vec_ops::field_update::uses(program).then(|| {
            intern_type(
                Signature {
                    params: vec![I64; 6],
                    results: vec![I64],
                },
                types,
                indexes,
            )
        });
        let rows = crate::vec_ops::nested::resolved_uses(program).then(|| {
            [4, 5].map(|count| {
                intern_type(
                    Signature {
                        params: vec![I64; count],
                        results: vec![I64],
                    },
                    types,
                    indexes,
                )
            })
        });
        Imports {
            legacy,
            field,
            keys,
            unique,
            update,
            rows,
        }
    })
}

pub(super) fn emit_imports(output: &mut Vec<u8>, types: &Imports) {
    if let Some(legacy) = types.legacy {
        for (name, ty) in [
            "spx_vec_leaf_new_v1",
            "spx_vec_leaf_push_v1",
            "spx_vec_leaf_clone_at_v1",
            "spx_vec_leaf_replace_v1",
            "spx_vec_leaf_reserve_v1",
            "spx_vec_leaf_sort_v1",
            "spx_vec_leaf_into_iter_v1",
            "spx_vec_leaf_iter_next_v1",
            "spx_vec_leaf_iter_drop_v1",
        ]
        .into_iter()
        .zip(legacy)
        {
            function_import(output, "env", name, ty);
        }
    }
    if let Some(ty) = types.field {
        function_import(output, "env", "spx_vec_leaf_field_read_v1", ty);
    }
    if let Some(ty) = types.keys {
        function_import(output, "env", "spx_vec_sort_by_v1", ty);
    }
    if let Some(ty) = types.unique {
        function_import(output, "env", field_unique::IMPORT, ty);
    }
    if let Some(ty) = types.update {
        function_import(output, "env", field_update::IMPORT, ty);
    }
    if let Some([length, cell]) = types.rows {
        function_import(output, "env", "spx_vec_leaf_row_len_v1", length);
        function_import(output, "env", "spx_vec_leaf_cell_v1", cell);
    }
}

/// The functions of `leaf_memory.txt` that take the place of an import, which is
/// that far after [`import_base`].
const MODULE_FUNCTIONS: [(&str, u32); 9] = [
    ("leaf_new", NEW),
    ("leaf_push", PUSH),
    ("leaf_clone", CLONE_AT),
    ("leaf_replace", REPLACE),
    ("leaf_reserve", RESERVE),
    ("leaf_sort", SORT),
    ("leaf_into_iter", INTO_ITER),
    ("leaf_iter_next", ITER_NEXT),
    ("leaf_iter_drop", ITER_DROP),
];

/// The imports that the functions of `leaf_memory.txt` call.
pub(super) fn module_imports(program: &ResolvedProgram) -> Vec<(&'static str, u32)> {
    let base = import_base(program);
    vec![
        ("host.leaf_new", base + NEW),
        ("host.leaf_push", base + PUSH),
        ("host.leaf_clone", base + CLONE_AT),
        ("host.leaf_replace", base + REPLACE),
        ("host.leaf_reserve", base + RESERVE),
        ("host.leaf_sort", base + SORT),
        ("host.leaf_into_iter", base + INTO_ITER),
        ("host.leaf_iter_next", base + ITER_NEXT),
        ("host.leaf_iter_drop", base + ITER_DROP),
        ("host.leaf_read", base + IMPORT_COUNT),
        ("host.leaf_update", field_update::import_index(program)),
        ("host.leaf_row_len", row_import(program, 0)),
        ("host.leaf_cell", row_import(program, 1)),
    ]
}

/// Nested-vector reads follow every older optional import.
fn row_import(program: &ResolvedProgram, offset: u32) -> u32 {
    sort_keys::import_index(program)
        + u32::from(binds_record_keys(program))
        + u32::from(crate::vec_ops::field_unique::uses(program))
        + u32::from(crate::vec_ops::field_update::uses(program))
        + offset
}

/// These imports follow those of `Box`. In a Web module the texts and
/// collections come between.
pub(super) fn import_base(program: &ResolvedProgram) -> u32 {
    let after_box = box_import_base(program)
        + if super::super::program_uses_box(program) {
            BOX_IMPORT_COUNT
        } else {
            0
        };
    if super::super::declared_io::active() {
        return after_box;
    }
    after_box
        + if string_runtime::program_uses_runtime(program) {
            string_runtime::import_count(program)
        } else {
            0
        }
        + if map_collections::uses(program) {
            map_collections::IMPORT_COUNT
        } else {
            0
        }
}

impl Emitter<'_> {
    fn leaf_const(&mut self, value: i64) {
        self.output.push(0x42);
        write_i64(self.output, value);
    }

    fn leaf_call(&mut self, offset: u32) {
        let function = self.leaf_import_function(offset);
        self.output.push(0x10);
        write_u32(self.output, function);
    }

    /// What answers the call of the import that far after [`import_base`].
    pub(in crate::wasm::aggregate) fn leaf_import_function(&self, offset: u32) -> u32 {
        let import = import_base(self.program) + offset;
        MODULE_FUNCTIONS
            .iter()
            .find(|(_, known)| *known == offset)
            .map_or(import, |(name, _)| self.module_function(name, import))
    }

    /// Reads one field of one element.
    pub(in crate::wasm::aggregate) fn leaf_read_function(&self) -> u32 {
        self.module_function("leaf_read", import_base(self.program) + IMPORT_COUNT)
    }

    fn leaf_metadata(&mut self, descriptor: &Descriptor) {
        self.leaf_const(descriptor.identity);
        self.leaf_const(descriptor.shape);
    }

    fn leaf_owner_epoch(
        &self,
        expr: &ResolvedExpr,
        args: &[ResolvedExpr],
    ) -> Result<Value, Diagnostic> {
        let epoch = crate::cleanup_plan::StorageId::CallArgument {
            call: expr.id.clone(),
            parameter_index: 0,
            value_expression: args[0].id.clone(),
        };
        Ok(Value::Scalar {
            local: *self
                .plan
                .cleanup_call_argument_carriers
                .get(&epoch)
                .ok_or_else(|| error("owned-leaf Vec owner has no checked call epoch"))?,
            ty: args[0].ty.clone(),
        })
    }

    fn leaf_result(&self, expr: &ResolvedExpr) -> Result<Value, Diagnostic> {
        if is_aggregate(self.program, &expr.ty)? {
            Ok(Value::Aggregate {
                pointer: self.plan.expr_pointer(expr)?,
                ty: expr.ty.clone(),
            })
        } else {
            Ok(Value::Scalar {
                local: self.plan.expr_scalar(expr)?,
                ty: expr.ty.clone(),
            })
        }
    }

    fn leaf_push_words(
        &mut self,
        value: &Value,
        descriptor: &Descriptor,
    ) -> Result<(), Diagnostic> {
        for (id, ty) in &descriptor.fields {
            let field = match id {
                Some(id) => self.project_value(value, id)?,
                None => value.clone(),
            };
            self.require_scalar(&field, ty, "owned-leaf Vec field")?;
            if owns(ty) {
                self.get_scalar(&field);
            } else {
                self.emit_vec_element_bits(&field, ty)?;
            }
        }
        for _ in descriptor.fields.len()..8 {
            self.leaf_const(0);
        }
        Ok(())
    }

    fn leaf_clear_words(
        &mut self,
        value: &Value,
        descriptor: &Descriptor,
    ) -> Result<(), Diagnostic> {
        for (id, ty) in &descriptor.fields {
            if owns(ty) {
                let field = match id {
                    Some(id) => self.project_value(value, id)?,
                    None => value.clone(),
                };
                self.clear_scalar(&field)?;
            }
        }
        Ok(())
    }

    pub(in crate::wasm::aggregate) fn leaf_validate_words(
        &mut self,
        scratch: Pointer,
        descriptor: &Descriptor,
    ) -> Result<(), Diagnostic> {
        let mut owned_positions = Vec::new();
        for (position, (_, ty)) in descriptor.fields.iter().enumerate() {
            let pointer = Pointer {
                local: scratch.local,
                offset: scratch.offset + position as u32 * 8,
            };
            if holds_words(ty) {
                // The length query authenticates the handle and its scalar tag.
                self.emit_pointer(pointer);
                self.load_scalar(&ResolvedType::I64);
                self.output.push(0x41);
                write_i64(self.output, i64::from(words_tag(self.program, ty)?));
                let length = self.vec_function(crate::vec_ops::VecOp::Len);
                self.output.push(0x10);
                write_u32(self.output, length);
                self.output.push(0x1a);
            } else if matches!(ty, ResolvedType::Bytes | ResolvedType::String) {
                owned_positions.push(position);
                self.emit_pointer(pointer);
                self.load_scalar(&ResolvedType::I64);
                self.output.extend([0x50, 0x04, 0x40, 0x05]); // zero carrier is empty
                self.emit_pointer(pointer);
                self.load_scalar(&ResolvedType::I64);
                self.leaf_const(i64::MIN);
                self.output.extend([0x83, 0x50]); // owned high bit absent
                self.trap_if();
                self.emit_pointer(pointer);
                self.load_scalar(&ResolvedType::I64);
                let view = self.byte_view_function();
                self.output.push(0x10);
                write_u32(self.output, view);
                self.output.push(0x1a);
                self.output.push(0x0b);
            } else {
                self.validate_record_scalar_bits(pointer, ty)?;
            }
        }
        if let [first, second] = owned_positions.as_slice() {
            let first = Pointer {
                local: scratch.local,
                offset: scratch.offset + *first as u32 * 8,
            };
            let second = Pointer {
                local: scratch.local,
                offset: scratch.offset + *second as u32 * 8,
            };
            self.emit_pointer(first);
            self.load_scalar(&ResolvedType::I64);
            self.output.push(0x50);
            self.output.push(0x45);
            self.emit_pointer(first);
            self.load_scalar(&ResolvedType::I64);
            self.emit_pointer(second);
            self.load_scalar(&ResolvedType::I64);
            self.output.extend([0x51, 0x71]);
            self.trap_if();
        }
        for position in descriptor.fields.len()..8 {
            self.emit_pointer(Pointer {
                local: scratch.local,
                offset: scratch.offset + position as u32 * 8,
            });
            self.load_scalar(&ResolvedType::I64);
            self.output.push(0x50);
            self.output.push(0x45);
            self.trap_if();
        }
        Ok(())
    }

    pub(in crate::wasm::aggregate) fn leaf_store_words(
        &mut self,
        destination: &Value,
        scratch: Pointer,
        descriptor: &Descriptor,
    ) -> Result<(), Diagnostic> {
        for (position, (id, ty)) in descriptor.fields.iter().enumerate() {
            let target = match id {
                Some(id) => self.project_value(destination, id)?,
                None => destination.clone(),
            };
            if let Value::ScalarMemory { pointer, .. } = &target {
                self.emit_pointer(*pointer);
            }
            self.emit_pointer(Pointer {
                local: scratch.local,
                offset: scratch.offset + position as u32 * 8,
            });
            self.load_scalar(&ResolvedType::I64);
            match ty {
                ResolvedType::Bytes
                | ResolvedType::String
                | ResolvedType::I64
                | ResolvedType::Usize => {}
                ResolvedType::F64 => self.output.push(0xbf),
                ResolvedType::F32 => self.output.extend([0xa7, 0xbe]),
                ResolvedType::I32 | ResolvedType::U8 | ResolvedType::Char | ResolvedType::Bool => {
                    self.output.push(0xa7)
                }
                _ if holds_words(ty) => {}
                _ => {
                    return Err(error(
                        "owned-leaf result field is outside admitted scalar profile",
                    ));
                }
            }
            match target {
                Value::Bottom => {
                    return Err(error("owned-leaf result field has no runtime storage"));
                }
                Value::ScalarMemory { .. } => self.store_scalar(ty),
                Value::Scalar { local, .. } => {
                    self.output.push(0x21);
                    write_u32(self.output, local);
                }
                Value::Aggregate { .. } => {
                    return Err(error("owned-leaf result field is aggregate"));
                }
            }
        }
        Ok(())
    }

    /// A copied vector has no descriptor of its records yet, which a sort or a
    /// uniqueness check of them asks for. Binding it changes no element.
    fn leaf_bind_rows(
        &mut self,
        expr: &ResolvedExpr,
        copy: &Value,
        descriptor: &Descriptor,
    ) -> Result<(), Diagnostic> {
        if !binds_record_keys(self.program) {
            return Ok(());
        }
        for (id, ty) in &descriptor.fields {
            let rows =
                crate::hir::owned_leaf_collection::record_rows(&self.program.declarations, ty);
            let (Some(id), Some(record)) = (id, rows) else {
                continue;
            };
            let field = self.project_value(copy, id)?;
            match &field {
                Value::ScalarMemory { pointer, .. } => {
                    self.emit_pointer(*pointer);
                    self.explicit_sort(expr, record, &field, true)?;
                    self.store_scalar(ty);
                }
                Value::Scalar { local, .. } => {
                    self.explicit_sort(expr, record, &field, true)?;
                    self.output.push(0x21);
                    write_u32(self.output, *local);
                }
                Value::Aggregate { .. } | Value::Bottom => {
                    return Err(error("copied Vec field has no runtime storage"));
                }
            }
        }
        Ok(())
    }

    fn leaf_null_result(
        &mut self,
        expr: &ResolvedExpr,
        result: &Value,
        status: i32,
    ) -> Result<(), Diagnostic> {
        self.output.push(0x21);
        write_u32(self.output, scalar_local(result)?);
        self.get_scalar(result);
        self.output.push(0x50);
        self.emit_vec_failure_if(expr, status)
    }

    fn leaf_preflight_index(
        &mut self,
        expr: &ResolvedExpr,
        owner: &Value,
        tag: i64,
        index: &Value,
    ) -> Result<(), Diagnostic> {
        self.get_scalar(index);
        self.get_scalar(owner);
        self.output.push(0x41);
        write_i64(self.output, tag);
        let length = self.vec_function(crate::vec_ops::VecOp::Len);
        self.output.push(0x10);
        write_u32(self.output, length);
        self.output.push(0x5a); // i64.ge_u
        self.emit_vec_failure_if(expr, STATUS_VEC_GET_OUT_OF_BOUNDS)
    }

    fn leaf_preflight_push(
        &mut self,
        expr: &ResolvedExpr,
        owner: &Value,
        tag: i64,
    ) -> Result<(), Diagnostic> {
        use crate::vec_ops::VecOp;
        for function in [VecOp::Len, VecOp::Capacity].map(|op| self.vec_function(op)) {
            self.get_scalar(owner);
            self.output.push(0x41);
            write_i64(self.output, tag);
            self.output.push(0x10);
            write_u32(self.output, function);
        }
        self.output.push(0x5a); // len >= capacity
        self.emit_vec_failure_if(expr, STATUS_VEC_PUSH_FULL)
    }

    pub(super) fn emit_owned_leaf_vec(
        &mut self,
        expr: &ResolvedExpr,
        op: crate::vec_ops::VecOp,
        element: &ResolvedType,
        args: &[ResolvedExpr],
    ) -> Result<Value, Diagnostic> {
        use crate::vec_ops::VecOp;
        let descriptor = descriptor(self.program, element)?;
        if !op.admits_owned_leaf()
            || args.len() != op.arity()
            || args
                .iter()
                .enumerate()
                .any(|(i, arg)| !op.accepts_resolved(i, &arg.ty, element))
        {
            return Err(error("owned-leaf Vec operation disagrees with checked HIR"));
        }
        require_type(
            &expr.ty,
            &op.resolved_return_type(element),
            "owned-leaf Vec result",
        )?;
        let result = self.leaf_result(expr)?;
        match op {
            VecOp::WithCapacity => {
                let capacity = self.emit_expr(&args[0])?;
                self.require_scalar(&capacity, &ResolvedType::Usize, "Vec capacity")?;
                self.leaf_metadata(&descriptor);
                self.get_scalar(&capacity);
                self.leaf_call(NEW);
                self.leaf_null_result(expr, &result, STATUS_VEC_ALLOCATION_FAILURE)?;
            }
            VecOp::Push | VecOp::Replace => {
                let _ = self.emit_expr(&args[0])?;
                let index = if op == VecOp::Replace {
                    let value = self.emit_expr(&args[1])?;
                    self.require_scalar(&value, &ResolvedType::Usize, "Vec index")?;
                    Some(value)
                } else {
                    None
                };
                let element_index = if index.is_some() { 2 } else { 1 };
                let mut element_value = self.emit_expr(&args[element_index])?;
                require_type(value_type(&element_value), element, "Vec owned element")?;
                let epoch = crate::cleanup_plan::StorageId::CallArgument {
                    call: expr.id.clone(),
                    parameter_index: element_index as u32,
                    value_expression: args[element_index].id.clone(),
                };
                if !self.plan.cleanup_storage_types.contains_key(&epoch) {
                    return Err(error("owned-leaf Vec element has no checked call epoch"));
                }
                if matches!(element_value, Value::Aggregate { .. }) {
                    if self
                        .call_argument_values
                        .insert(epoch, element_value.clone())
                        .is_some()
                    {
                        return Err(error("owned-leaf Vec element call epoch repeats"));
                    }
                } else {
                    element_value = Value::Scalar {
                        local: *self
                            .plan
                            .cleanup_call_argument_carriers
                            .get(&epoch)
                            .ok_or_else(|| error("owned-leaf Vec element carrier is not staged"))?,
                        ty: element.clone(),
                    };
                }
                let owner = self.leaf_owner_epoch(expr, args)?;
                if let Some(index) = &index {
                    self.leaf_preflight_index(expr, &owner, descriptor.tag, index)?;
                } else {
                    self.leaf_preflight_push(expr, &owner, descriptor.tag)?;
                }
                self.get_scalar(&owner);
                self.leaf_metadata(&descriptor);
                if let Some(index) = &index {
                    self.get_scalar(index);
                }
                self.leaf_push_words(&element_value, &descriptor)?;
                self.leaf_call(if index.is_some() { REPLACE } else { PUSH });
                self.leaf_null_result(expr, &result, STATUS_VEC_ALLOCATION_FAILURE)?;
                self.apply_call_commit(&expr.id)?;
                self.clear_scalar(&owner)?;
                self.leaf_clear_words(&element_value, &descriptor)?;
            }
            VecOp::CloneAt => {
                let borrowed = self.emit_vec_borrow_place(&args[0], element)?;
                let index = self.emit_expr(&args[1])?;
                self.require_scalar(&index, &ResolvedType::Usize, "Vec clone index")?;
                self.leaf_preflight_index(expr, &borrowed, descriptor.tag, &index)?;
                let scratch = Pointer {
                    local: self.plan.frame_base,
                    offset: *self
                        .plan
                        .owned_leaf_scratch
                        .get(&expr.id)
                        .ok_or_else(|| error("owned-leaf clone scratch is absent"))?,
                };
                self.fill(scratch, 0xa5, 64);
                self.get_scalar(&borrowed);
                self.leaf_metadata(&descriptor);
                self.get_scalar(&index);
                self.emit_pointer(scratch);
                self.leaf_call(CLONE_AT);
                self.output.push(0x22); // retain host status before selection
                write_u32(self.output, self.plan.status);
                self.output.extend([0x41, 0x01, 0x46]); // allocation refusal
                self.emit_vec_failure_if(expr, STATUS_VEC_ALLOCATION_FAILURE)?;
                self.output.push(0x20);
                write_u32(self.output, self.plan.status);
                self.output.extend([0x45, 0x45]); // any other nonzero is a broken host
                self.trap_if();
                self.leaf_validate_words(scratch, &descriptor)?;
                self.leaf_store_words(&result, scratch, &descriptor)?;
                self.leaf_bind_rows(expr, &result, &descriptor)?;
            }
            VecOp::ReserveOwned | VecOp::SortOwned | VecOp::SortBy | VecOp::Clear | VecOp::Pop => {
                let _ = self.emit_expr(&args[0])?;
                let additional = if op == VecOp::ReserveOwned {
                    let value = self.emit_expr(&args[1])?;
                    self.require_scalar(&value, &ResolvedType::Usize, "Vec reserve additional")?;
                    Some(value)
                } else {
                    None
                };
                let owner = self.leaf_owner_epoch(expr, args)?;
                self.get_scalar(&owner);
                if matches!(op, VecOp::Clear | VecOp::Pop) {
                    self.output.push(0x41);
                    write_i64(self.output, descriptor.tag);
                    if op == VecOp::Pop {
                        self.output.push(0x42);
                        write_i64(self.output, 1);
                    }
                    let function = self.vec_function(op);
                    self.output.push(0x10);
                    write_u32(self.output, function);
                } else if op == VecOp::SortBy {
                    // owner was pushed above; explicit_sort emits it itself.
                    self.output.push(0x1a);
                    self.explicit_sort(expr, element, &owner, false)?;
                } else {
                    self.leaf_metadata(&descriptor);
                    if let Some(value) = &additional {
                        self.get_scalar(value);
                    }
                    self.leaf_call(if additional.is_some() { RESERVE } else { SORT });
                }
                self.output.push(0x21);
                write_u32(self.output, scalar_local(&result)?);
                self.get_scalar(&result);
                self.output.push(0x50);
                // Clear and sort are infallible after authenticated staging.
                // A null host result violates the private ABI; it is not an
                // allocation failure lane in the canonical cleanup plan.
                if op == VecOp::ReserveOwned {
                    self.emit_vec_failure_if(expr, STATUS_VEC_ALLOCATION_FAILURE)?;
                } else if op == VecOp::Pop {
                    self.emit_vec_failure_if(expr, STATUS_VEC_GET_OUT_OF_BOUNDS)?;
                } else {
                    self.trap_if();
                }
                self.apply_call_commit(&expr.id)?;
                self.clear_scalar(&owner)?;
            }
            VecOp::Len | VecOp::Capacity => {
                let borrowed = self.emit_vec_borrow_place(&args[0], element)?;
                self.get_scalar(&borrowed);
                self.output.push(0x41);
                write_i64(self.output, descriptor.tag);
                let function = self.vec_function(op);
                self.output.push(0x10);
                write_u32(self.output, function);
                self.output.push(0x21);
                write_u32(self.output, scalar_local(&result)?);
            }
            VecOp::Cell | VecOp::RowLen => {
                let borrowed = self.emit_vec_borrow_place(&args[0], element)?;
                let row = self.emit_expr(&args[1])?;
                self.require_scalar(&row, &ResolvedType::Usize, "nested Vec row")?;
                let column = if op == VecOp::Cell {
                    let column = self.emit_expr(&args[2])?;
                    self.require_scalar(&column, &ResolvedType::Usize, "nested Vec column")?;
                    Some(column)
                } else {
                    None
                };
                self.leaf_preflight_index(expr, &borrowed, descriptor.tag, &row)?;
                if let Some(column) = &column {
                    self.get_scalar(column);
                }
                self.get_scalar(&borrowed);
                self.leaf_metadata(&descriptor);
                self.get_scalar(&row);
                let length = self.module_function("leaf_row_len", row_import(self.program, 0));
                self.output.push(0x10);
                write_u32(self.output, length);
                if let Some(column) = &column {
                    self.output.push(0x5a); // column >= row length
                    self.emit_vec_failure_if(expr, STATUS_VEC_GET_OUT_OF_BOUNDS)?;
                    self.get_scalar(&borrowed);
                    self.leaf_metadata(&descriptor);
                    self.get_scalar(&row);
                    self.get_scalar(column);
                    let cell = self.module_function("leaf_cell", row_import(self.program, 1));
                    self.output.push(0x10);
                    write_u32(self.output, cell);
                    self.store_vec_element_bits(&result, &expr.ty)?;
                } else {
                    self.output.push(0x21);
                    write_u32(self.output, scalar_local(&result)?);
                }
            }
            VecOp::StrAt | VecOp::Get | VecOp::Set | VecOp::ReserveExact | VecOp::Sort => {
                return Err(error("owned-leaf Vec old operation is not admitted"));
            }
            VecOp::UniqueBy | VecOp::UpdateField => {
                return Err(error(
                    "field uniqueness requires its exact borrowed receiver",
                ));
            }
        }
        Ok(result)
    }
}
