//! Compiler-owned ordinary algebraic declarations.
//!
//! These declarations participate in name resolution, HIR, type facts, and
//! Graph meaning exactly like source variants, but are never projected into a
//! user's canonical `.spx` file. The revision digest binds this schema so an
//! implicit-prelude change cannot silently retain an old semantic base.

pub(crate) mod owned_payload;

use crate::ast::program_source::ProgramSource;
use std::fmt::Write as _;
use std::sync::OnceLock;

use sha2::{Digest, Sha256};

use crate::ast::{
    FieldDeclaration, ModuleUseKind, Span, Type, TypeDeclaration, TypeDeclarationKind,
    TypeParameterDeclaration, VariantCaseDeclaration,
};

pub(crate) const SCHEMA_V1: &str = "semaprax.prelude.v1";
pub(crate) const SCHEMA_V2: &str = "semaprax.prelude.v2";
pub(crate) const SCHEMA_V3: &str = "semaprax.prelude.v3";
pub(crate) const SCHEMA_V4: &str = "semaprax.prelude.v4";
pub(crate) const SCHEMA_V5: &str = "semaprax.prelude.v5";
pub(crate) const SCHEMA_V6: &str = "semaprax.prelude.v6";
pub(crate) const SCHEMA_V7: &str = "semaprax.prelude.v7";
pub(crate) const SCHEMA_V8: &str = "semaprax.prelude.v8";
pub(crate) const SCHEMA_V9: &str = "semaprax.prelude.v9";
pub(crate) const SCHEMA_V10: &str = "semaprax.prelude.v10";
pub(crate) const SCHEMA_V11: &str = "semaprax.prelude.v11";
pub(crate) const SCHEMA_V12: &str = "semaprax.prelude.v12";
#[path = "prelude_field_update.rs"]
pub(crate) mod field_update;
pub(crate) const SCHEMA_V19: &str = "semaprax.prelude.v19";
#[path = "prelude_nested_vec.rs"]
pub(crate) mod nested_vec;
pub(crate) const SCHEMA_V20: &str = "semaprax.prelude.v20";
#[path = "prelude_vec_pop.rs"]
pub(crate) mod vec_pop;
pub(crate) const SCHEMA_V21: &str = "semaprax.prelude.v21";
pub(crate) const SCHEMA_V18: &str = "semaprax.prelude.v18";
#[path = "prelude_field_unique.rs"]
pub(crate) mod field_unique;
pub(crate) const SCHEMA_V17: &str = "semaprax.prelude.v17";
pub(crate) const SCHEMA_V16: &str = "semaprax.prelude.v16";
#[path = "prelude_static_text.rs"]
pub(crate) mod static_text;
pub(crate) const SCHEMA_V15: &str = "semaprax.prelude.v15";
#[path = "prelude_sort_keys.rs"]
pub(crate) mod sort_keys;
#[path = "prelude_string_slots.rs"]
pub(crate) mod string_slots;
pub(crate) const SCHEMA_V14: &str = "semaprax.prelude.v14";
#[path = "prelude_owned_leaf.rs"]
pub(crate) mod owned_leaf;
pub(crate) const SCHEMA_V13: &str = "semaprax.prelude.v13";
#[path = "prelude_map.rs"]
mod collections;
pub(crate) use collections::{contract_bytes_v13, digest_text_v13};
#[path = "prelude_sort.rs"]
mod sorting;
pub(crate) use sorting::{contract_bytes_v12, digest_text_v12};

#[cfg(test)]
#[path = "prelude/base_original.rs"]
mod base_original;
#[path = "prelude/base_schema.rs"]
pub(crate) mod base_schema;

pub(crate) const OPTION_ID: &str = "core.option";
pub(crate) const OPTION_NONE_ID: &str = "core.option.none";
pub(crate) const OPTION_SOME_ID: &str = "core.option.some";
pub(crate) const OPTION_SOME_VALUE_ID: &str = "core.option.some.value";

pub(crate) const RESULT_ID: &str = "core.result";
pub(crate) const RESULT_OK_ID: &str = "core.result.ok";
pub(crate) const RESULT_OK_VALUE_ID: &str = "core.result.ok.value";
pub(crate) const RESULT_ERR_ID: &str = "core.result.err";
pub(crate) const RESULT_ERR_ERROR_ID: &str = "core.result.err.error";
// Addressable byte arrays give every codegen unit the same backing storage.
// A static &str only fixes the reference's address; its literal can be copied
// when that reference is evaluated in a constant used by another codegen unit.
static VEC_ID_STORAGE: [u8; 8] = *b"core.vec";
static BOX_ID_STORAGE: [u8; 8] = *b"core.box";
pub(crate) static VEC_ID: &str = match std::str::from_utf8(&VEC_ID_STORAGE) {
    Ok(text) => text,
    Err(_) => panic!("compiler Vec identity must be UTF-8"),
};
pub(crate) static BOX_ID: &str = match std::str::from_utf8(&BOX_ID_STORAGE) {
    Ok(text) => text,
    Err(_) => panic!("compiler Box identity must be UTF-8"),
};

// Literal patterns keep Clippy's constant evaluator away from static memory.
// Runtime identities above retain the one addressable backing on every host.
pub(crate) const VEC_PATTERN_ID: &str = "core.vec";
pub(crate) const BOX_PATTERN_ID: &str = "core.box";

/// The owning construction of the process prelude table. The `OnceLock` below
/// is its only production caller; declarations, order and bytes are unchanged.
fn owned_declarations() -> Vec<TypeDeclaration> {
    vec![
        option(),
        result(),
        owned_vec(),
        owned_box(),
        owned_iter(),
        iter_step(),
        immutable_list(),
        list_step(),
        crate::stdin_stream_ops::declaration(),
        collections::declaration(false),
        collections::declaration(true),
    ]
}

pub(crate) fn declarations() -> &'static [TypeDeclaration] {
    static DECLARATIONS: OnceLock<Vec<TypeDeclaration>> = OnceLock::new();
    DECLARATIONS.get_or_init(owned_declarations)
}

/// Test-only access to a fresh, caller-owned copy of the same construction,
/// so allocation controls can measure it through Drop without the cache.
#[cfg(test)]
pub(crate) fn owned_declarations_for_tests() -> Vec<TypeDeclaration> {
    owned_declarations()
}

/// Independent reference: the complete original `OnceLock` initializer body,
/// retained verbatim before the owning factory was extracted.
#[cfg(test)]
#[allow(
    clippy::redundant_closure_call,
    reason = "complete original OnceLock initializer retained byte-exact as an independent receiving oracle"
)]
pub(crate) fn original_initializer_reference() -> Vec<TypeDeclaration> {
    (|| {
        vec![
            option(),
            result(),
            owned_vec(),
            owned_box(),
            owned_iter(),
            iter_step(),
            immutable_list(),
            list_step(),
            crate::stdin_stream_ops::declaration(),
            collections::declaration(false),
            collections::declaration(true),
        ]
    })()
}

pub(crate) fn declarations_for_program(program: &dyn ProgramSource) -> &'static [TypeDeclaration] {
    if crate::map_ops::program_uses(program) {
        declarations()
    } else if crate::stdin_stream_ops::program_uses(program)
        || crate::source_verify::program_uses_record_iterator(program)
    {
        &declarations()[..9]
    } else if crate::list_ops::program_uses_list(program) {
        &declarations()[..8]
    } else if crate::iterator_ops::program_uses_iterator(program) {
        &declarations()[..6]
    } else if crate::box_ops::program_uses_owned_payload(program) || program_uses_box(program) {
        &declarations()[..4]
    } else if program_uses_vec(program) {
        &declarations()[..3]
    } else {
        &declarations()[..2]
    }
}

/// The source twin of `hir::variant_argument`.
pub(crate) fn ast_variant_argument(name: &str, argument: &Type) -> bool {
    matches!(argument, Type::I64 | Type::Bool)
        || (matches!(name, "Option" | "Result")
            && crate::source_verify::is_scalar_source_type(argument))
}

/// What a refusal of such an argument says is admitted.
pub(crate) fn variant_argument_label(name: &str) -> &'static str {
    if matches!(name, "Option" | "Result") {
        "Copy scalar"
    } else {
        "`i64` or `bool`"
    }
}

/// `Option` or `Result` of Copy scalars, the instances that are Copy. No module
/// can declare or import a type under these names.
pub(crate) fn ast_copy_outcome(ty: &Type) -> bool {
    matches!(ty, Type::Named { name, arguments }
        if matches!((name.as_str(), arguments.len()), ("Option", 1) | ("Result", 2))
            && arguments.iter().all(crate::source_verify::is_scalar_source_type))
}

/// The same instances inside a generic record, where an argument may also be one
/// of the type parameters of that record.
pub(crate) fn ast_copy_outcome_template(
    ty: &Type,
    parameters: &std::collections::HashSet<&str>,
) -> bool {
    matches!(ty, Type::Named { name, arguments }
    if matches!((name.as_str(), arguments.len()), ("Option", 1) | ("Result", 2))
        && arguments.iter().all(|argument| {
            crate::source_verify::is_scalar_source_type(argument)
                || matches!(argument, Type::Named { name, arguments }
                    if arguments.is_empty() && parameters.contains(name.as_str()))
        }))
}

pub(crate) fn is_reserved_type_name(name: &str) -> bool {
    matches!(
        name,
        "Option"
            | "Result"
            | "Vec"
            | "Iter"
            | "IterStep"
            | "List"
            | "ListStep"
            | "StdinReader"
            | "Map"
            | "Set"
    )
}

pub(crate) fn is_compiler_owned_id(id: &str) -> bool {
    matches!(
        id,
        crate::map_ops::MAP_ID
            | crate::map_ops::SET_ID
            | crate::stdin_stream_ops::READER_ID
            | OPTION_ID
            | OPTION_NONE_ID
            | OPTION_SOME_ID
            | OPTION_SOME_VALUE_ID
            | RESULT_ID
            | RESULT_OK_ID
            | RESULT_OK_VALUE_ID
            | RESULT_ERR_ID
            | RESULT_ERR_ERROR_ID
            | VEC_PATTERN_ID
            | BOX_PATTERN_ID
            | crate::iterator_ops::ITER_ID
            | crate::iterator_ops::STEP_ID
            | crate::iterator_ops::DONE_ID
            | crate::iterator_ops::YIELD_ID
            | crate::iterator_ops::ITEM_ID
            | crate::iterator_ops::REST_ID
            | crate::list_ops::LIST_ID
            | crate::list_ops::STEP_ID
            | crate::list_ops::NIL_CASE_ID
            | crate::list_ops::CONS_CASE_ID
            | crate::list_ops::HEAD_ID
            | crate::list_ops::TAIL_ID
    )
}

pub(crate) fn all_ids_v1() -> [&'static str; 9] {
    [
        OPTION_ID,
        OPTION_NONE_ID,
        OPTION_SOME_ID,
        OPTION_SOME_VALUE_ID,
        RESULT_ID,
        RESULT_OK_ID,
        RESULT_OK_VALUE_ID,
        RESULT_ERR_ID,
        RESULT_ERR_ERROR_ID,
    ]
}

pub(crate) fn all_type_ids_v2() -> [&'static str; 10] {
    [
        OPTION_ID,
        OPTION_NONE_ID,
        OPTION_SOME_ID,
        OPTION_SOME_VALUE_ID,
        RESULT_ID,
        RESULT_OK_ID,
        RESULT_OK_VALUE_ID,
        RESULT_ERR_ID,
        RESULT_ERR_ERROR_ID,
        VEC_ID,
    ]
}
pub(crate) fn all_type_ids_v4() -> [&'static str; 11] {
    [
        OPTION_ID,
        OPTION_NONE_ID,
        OPTION_SOME_ID,
        OPTION_SOME_VALUE_ID,
        RESULT_ID,
        RESULT_OK_ID,
        RESULT_OK_VALUE_ID,
        RESULT_ERR_ID,
        RESULT_ERR_ERROR_ID,
        VEC_ID,
        BOX_ID,
    ]
}
pub(crate) fn all_type_ids_v7() -> [&'static str; 17] {
    [
        OPTION_ID,
        OPTION_NONE_ID,
        OPTION_SOME_ID,
        OPTION_SOME_VALUE_ID,
        RESULT_ID,
        RESULT_OK_ID,
        RESULT_OK_VALUE_ID,
        RESULT_ERR_ID,
        RESULT_ERR_ERROR_ID,
        VEC_ID,
        BOX_ID,
        crate::iterator_ops::ITER_ID,
        crate::iterator_ops::STEP_ID,
        crate::iterator_ops::DONE_ID,
        crate::iterator_ops::YIELD_ID,
        crate::iterator_ops::ITEM_ID,
        crate::iterator_ops::REST_ID,
    ]
}

pub(crate) fn all_type_ids_v9() -> [&'static str; 23] {
    let mut ids = [""; 23];
    let earlier = all_type_ids_v7();
    ids[..17].copy_from_slice(&earlier);
    ids[17..].copy_from_slice(&[
        crate::list_ops::LIST_ID,
        crate::list_ops::STEP_ID,
        crate::list_ops::NIL_CASE_ID,
        crate::list_ops::CONS_CASE_ID,
        crate::list_ops::HEAD_ID,
        crate::list_ops::TAIL_ID,
    ]);
    ids
}

pub(crate) fn all_reserved_ids() -> [&'static str; 67] {
    let mut ids = [""; 67];
    ids[..46].copy_from_slice(&[
        OPTION_ID,
        OPTION_NONE_ID,
        OPTION_SOME_ID,
        OPTION_SOME_VALUE_ID,
        RESULT_ID,
        RESULT_OK_ID,
        RESULT_OK_VALUE_ID,
        RESULT_ERR_ID,
        RESULT_ERR_ERROR_ID,
        VEC_ID,
        crate::vec_ops::WITH_CAPACITY_ID,
        crate::vec_ops::PUSH_ID,
        crate::vec_ops::LEN_ID,
        crate::vec_ops::CAPACITY_ID,
        crate::vec_ops::GET_ID,
        crate::vec_ops::RESERVE_EXACT_ID,
        crate::vec_ops::SET_ID,
        crate::vec_ops::CLEAR_ID,
        crate::vec_ops::SORT_ID,
        BOX_ID,
        crate::box_ops::NEW_ID,
        crate::box_ops::GET_ID,
        crate::box_ops::INTO_INNER_ID,
        crate::iterator_ops::ITER_ID,
        crate::iterator_ops::STEP_ID,
        crate::iterator_ops::DONE_ID,
        crate::iterator_ops::YIELD_ID,
        crate::iterator_ops::ITEM_ID,
        crate::iterator_ops::REST_ID,
        crate::iterator_ops::INTO_ITER_ID,
        crate::iterator_ops::NEXT_ID,
        crate::list_ops::LIST_ID,
        crate::list_ops::STEP_ID,
        crate::list_ops::NIL_CASE_ID,
        crate::list_ops::CONS_CASE_ID,
        crate::list_ops::HEAD_ID,
        crate::list_ops::TAIL_ID,
        crate::list_ops::NIL_ID,
        crate::list_ops::CONS_ID,
        crate::list_ops::UNCONS_ID,
        crate::stdin_stream_ops::READER_ID,
        crate::stdin_stream_ops::DROP_ID,
        crate::stdin_stream_ops::OPEN_ID,
        crate::stdin_stream_ops::NEXT_ID,
        crate::stdin_stream_ops::CHUNK_ID,
        crate::stdin_stream_ops::EOF_ID,
    ]);
    ids[46..66].copy_from_slice(&crate::map_ops::reserved_ids());
    ids[66] = crate::construction_fusion::partition::ID;
    ids
}

pub(crate) fn all_ids() -> [&'static str; 9] {
    all_ids_v1()
}

pub(crate) fn contract_bytes_v1() -> Vec<u8> {
    contract_bytes_for(SCHEMA_V1, &declarations()[..2])
}

pub(crate) fn contract_bytes_v2() -> Vec<u8> {
    let mut output = contract_bytes_for(SCHEMA_V2, &declarations()[..3]);
    write_vec_contract(&mut output);
    output
}

pub(crate) fn contract_bytes_v3() -> Vec<u8> {
    let mut output = contract_bytes_for(SCHEMA_V3, &declarations()[..3]);
    write_vec_contract(&mut output);
    write_vec_v3_contract(&mut output);
    output
}

fn write_vec_v3_contract(output: &mut Vec<u8>) {
    let mut contract = String::new();
    write!(
        contract,
        "operation {} {} <T>(own:Vec<T>,value:usize)->own:Vec<T>\noperation {} {} <T>(own:Vec<T>,value:usize,value:T)->own:Vec<T>\noperation {} {} <T>(own:Vec<T>)->own:Vec<T>\nrule reserve_exact target_capacity=max(old_capacity,length+additional) overflow_or_above_max_or_allocation_failure={}:{}\nrule set index_out_of_bounds={}:{}\nrule clear length=0 capacity=old_capacity\nrule successful_owner_mutation generation=next\n",
        crate::vec_ops::RESERVE_EXACT_ID,
        crate::vec_ops::RESERVE_EXACT_NAME,
        crate::vec_ops::SET_ID,
        crate::vec_ops::SET_NAME,
        crate::vec_ops::CLEAR_ID,
        crate::vec_ops::CLEAR_NAME,
        crate::vec_ops::STATUS_DOMAIN,
        crate::vec_ops::ALLOCATION_FAILURE_CODE,
        crate::vec_ops::STATUS_DOMAIN,
        crate::vec_ops::GET_OUT_OF_BOUNDS_CODE,
    )
    .expect("writing to String cannot fail");
    output.extend_from_slice(contract.as_bytes());
}

pub(crate) fn contract_bytes_v4() -> Vec<u8> {
    // v4 froze before Iter and IterStep existed.  New compiler declarations
    // must never rewrite this historical contract or digest.
    let mut output = contract_bytes_for(SCHEMA_V4, &declarations()[..4]);
    write_vec_contract(&mut output);
    write_vec_v3_contract(&mut output);
    let mut contract = String::new();
    write!(contract, "operation {} {} <T>(value:T)->own:Box<T>\noperation {} {} <T>(borrow:Box<T>)->value:T\noperation {} {} <T>(own:Box<T>)->value:T\nelements i64,i32,u8,usize,char,f32,f64,bool\nlimit max_live_allocations {}\nstatus {} allocation_failure:{}\n", crate::box_ops::NEW_ID, crate::box_ops::NEW_NAME, crate::box_ops::GET_ID, crate::box_ops::GET_NAME, crate::box_ops::INTO_INNER_ID, crate::box_ops::INTO_INNER_NAME, crate::box_ops::MAX_LIVE_ALLOCATIONS, crate::box_ops::STATUS_DOMAIN, crate::box_ops::ALLOCATION_FAILURE_CODE).expect("writing to String cannot fail");
    output.extend_from_slice(contract.as_bytes());
    output
}
/// The schema is the complete first line. Keep the existing allocation
/// when extending a predecessor, including the wider v9 to v10 header.
pub(crate) fn advance_contract(bytes: Vec<u8>, previous: &str, next: &str) -> String {
    let mut contract = String::from_utf8(bytes).expect("compiler prelude is UTF-8");
    assert_eq!(
        contract.split_once('\n').map(|(header, _)| header),
        Some(previous)
    );
    contract.replace_range(..previous.len(), next);
    contract
}

fn digest_text(digest: [u8; 32]) -> String {
    let mut output = String::with_capacity("sha256:".len() + digest.len() * 2);
    write!(output, "sha256:{:x}", crate::digest_hex::LowerHex(digest))
        .expect("writing to String cannot fail");
    output
}

pub(crate) fn contract_digest(contract: &[u8]) -> String {
    digest_text(Sha256::digest(contract).into())
}

pub(crate) fn contract_bytes_v5() -> Vec<u8> {
    let mut output = advance_contract(contract_bytes_v4(), SCHEMA_V4, SCHEMA_V5).into_bytes();
    output.extend_from_slice(b"operation core.box.new box_new <Bytes>(own:Bytes)->own:Box<Bytes>\noperation core.box.into-inner box_into_inner <Bytes>(own:Box<Bytes>)->own:Bytes\nrule core.box.get <Bytes>=closed\nwasm_imports spx_box_new_v2,spx_box_get_v2,spx_box_into_inner_v2,spx_box_drop_v2\n");
    output
}

pub(crate) fn contract_bytes_v6() -> Vec<u8> {
    let mut output = advance_contract(contract_bytes_v5(), SCHEMA_V5, SCHEMA_V6).into_bytes();
    output.extend_from_slice(b"profile core.vec.owned-bytes.v1 element:Bytes carrier_charge:16 max_capacity:8192\noperation core.vec.with-capacity vec_with_capacity <Bytes>(value:usize)->own:Vec<Bytes>\noperation core.vec.push vec_push <Bytes>(own:Vec<Bytes>,own:Bytes)->own:Vec<Bytes>\noperation core.vec.len vec_len <Bytes>(borrow:Vec<Bytes>)->value:usize\noperation core.vec.capacity vec_capacity <Bytes>(borrow:Vec<Bytes>)->value:usize\noperation core.vec.reserve-exact vec_reserve_exact <Bytes>(own:Vec<Bytes>,value:usize)->own:Vec<Bytes>\noperation core.vec.set vec_set <Bytes>(own:Vec<Bytes>,value:usize,own:Bytes)->own:Vec<Bytes>\noperation core.vec.clear vec_clear <Bytes>(own:Vec<Bytes>)->own:Vec<Bytes>\nrule core.vec.get <Bytes>=closed\nrule owned_vec_push_set_reserve failure_before_owner_commit\nrule owned_vec_set drops_replaced_payload_once\nrule owned_vec_clear_drop drops_initialized_payloads_in_index_order\nwasm_imports spx_vec_with_capacity_v2,spx_vec_push_v2,spx_vec_len_v2,spx_vec_capacity_v2,spx_vec_get_v2,spx_vec_drop_v2,spx_vec_reserve_exact_v2,spx_vec_set_v2,spx_vec_clear_v2\n");
    output
}

pub(crate) fn contract_bytes_v7() -> Vec<u8> {
    let mut output = advance_contract(contract_bytes_v6(), SCHEMA_V6, SCHEMA_V7).into_bytes();
    output.extend_from_slice(b"record core.iter Iter<T>\nrepresentation core.iter opaque logical:Vec<T>,cursor:usize\nvariant core.iter-step IterStep<T>\n0 core.iter-step.done Done\n1 core.iter-step.yield Yield core.iter-step.yield.item:item:T core.iter-step.yield.rest:rest:Iter<T>\noperation core.vec.into-iter vec_into_iter <T>(own:Vec<T>)->own:Iter<T>\noperation core.iter.next iter_next <T>(own:Iter<T>)->own:IterStep<T>\nelements i64,i32,u8,usize,char,f32,f64,bool\nrule iter_next consumes_iterator_and_yield_rest_owns_successor\nrule iter_done_has_no_payload\ncleanup_plan semaprax.cleanup-plan.v10\n");
    output
}

pub(crate) fn contract_bytes_v8() -> Vec<u8> {
    let mut output = advance_contract(contract_bytes_v7(), SCHEMA_V7, SCHEMA_V8).into_bytes();
    output.extend_from_slice(b"profile core.iter.owned-bytes.v2 element:Bytes\noperation core.vec.into-iter vec_into_iter <Bytes>(own:Vec<Bytes>)->own:Iter<Bytes>\noperation core.iter.next iter_next <Bytes>(own:Iter<Bytes>)->own:IterStep<Bytes>\nrule owned_iter distinct_authority initialized_window:[cursor,length) detached_prefix:[0,cursor)\nrule owned_iter_next validation_before_commit atomic_item_and_remainder_transfer\nrule owned_iter_drop suffix_index_order_then_backing\nrule owned_iter_yield owners:item,rest\ncleanup_plan semaprax.cleanup-plan.v13\nwasm_import env.spx_iter_bytes_into_v2 (i64,i32)->i32\nwasm_import env.spx_iter_bytes_next_v2 (i64,i64,i32)->i32\nwasm_import env.spx_iter_bytes_drop_v2 (i64,i64)->void\n");
    output
}
pub(crate) fn contract_bytes_v9() -> Vec<u8> {
    let mut output = advance_contract(contract_bytes_v8(), SCHEMA_V8, SCHEMA_V9).into_bytes();
    output.extend_from_slice(b"record core.list List<i64>\nrepresentation core.list immutable Nil|Cons(head:i64,tail:List<i64>)\nvariant core.list-step ListStep<i64>\n0 core.list-step.nil Nil\n1 core.list-step.cons Cons core.list-step.cons.head:head:i64 core.list-step.cons.tail:tail:List<i64>\noperation core.list.nil list_nil ()->List<i64>\noperation core.list.cons list_cons (head:i64,tail:List<i64>)->List<i64>\noperation core.list.uncons list_uncons (list:List<i64>)->ListStep<i64>\nlimit max_length:8192\nrule constructor_failure_leaves_input_unchanged\nrule uncons_shares_immutable_tail\n");
    output
}
pub(crate) fn contract_bytes_v10() -> Vec<u8> {
    crate::stdin_stream_ops::contract_bytes()
}
pub(crate) fn contract_bytes_v11() -> Vec<u8> {
    let mut output = advance_contract(contract_bytes_v10(), SCHEMA_V10, SCHEMA_V11).into_bytes();
    output.extend_from_slice(b"profile core.iter.owned-record.v3 element:explicit-record(two:Bytes,one:CopyScalar)\noperation core.vec.into-iter vec_into_iter <Record>(own:Vec<Record>)->own:Iter<Record>\noperation core.iter.next iter_next <Record>(own:Iter<Record>)->own:IterStep<Record>\nrule owned_record_iter nominal_and_field_id_authentication\nrule owned_record_iter_next atomic_whole_record_and_remainder_transfer\nrule owned_record_iter_drop suffix_leaf_order_then_backing\nwasm_import env.spx_iter_record_into_v3 (i64,i32)->i32\nwasm_import env.spx_iter_record_next_v3 (i64,i64,i32,i32,i32,i32,i32)->i32\nwasm_import env.spx_iter_record_drop_v3 (i64,i64)->void\n");
    output
}
pub(crate) fn digest_text_v11() -> String {
    contract_digest(&contract_bytes_v11())
}
pub(crate) fn digest_text_v9() -> String {
    contract_digest(&contract_bytes_v9())
}
pub(crate) fn digest_text_v8() -> String {
    contract_digest(&contract_bytes_v8())
}

pub(crate) fn digest_text_v6() -> String {
    contract_digest(&contract_bytes_v6())
}

pub(crate) fn digest_text_v7() -> String {
    contract_digest(&contract_bytes_v7())
}

fn write_vec_contract(output: &mut Vec<u8>) {
    let mut contract = String::new();
    write!(
        contract,
        "elements i64,i32,u8,usize,char,f32,f64,bool\noperation {} {} <T>(value:usize)->own:Vec<T>\noperation {} {} <T>(own:Vec<T>,value:T)->own:Vec<T>\noperation {} {} <T>(borrow:Vec<T>)->value:usize\noperation {} {} <T>(borrow:Vec<T>)->value:usize\noperation {} {} <T>(borrow:Vec<T>,value:usize)->value:T\nlimit max_capacity {}\nstatus {} push_full:{} get_out_of_bounds:{} allocation_failure:{}\n",
        crate::vec_ops::WITH_CAPACITY_ID,
        crate::vec_ops::WITH_CAPACITY_NAME,
        crate::vec_ops::PUSH_ID,
        crate::vec_ops::PUSH_NAME,
        crate::vec_ops::LEN_ID,
        crate::vec_ops::LEN_NAME,
        crate::vec_ops::CAPACITY_ID,
        crate::vec_ops::CAPACITY_NAME,
        crate::vec_ops::GET_ID,
        crate::vec_ops::GET_NAME,
        crate::vec_ops::MAX_CAPACITY,
        crate::vec_ops::STATUS_DOMAIN,
        crate::vec_ops::PUSH_FULL_CODE,
        crate::vec_ops::GET_OUT_OF_BOUNDS_CODE,
        crate::vec_ops::ALLOCATION_FAILURE_CODE,
    )
    .expect("writing to String cannot fail");
    output.extend_from_slice(contract.as_bytes());
}

fn contract_bytes_for(schema: &str, declarations: &[TypeDeclaration]) -> Vec<u8> {
    let mut output = String::new();
    writeln!(output, "{schema}").expect("writing to String cannot fail");
    for declaration in declarations {
        write!(
            output,
            "{} {} {}<",
            match declaration.kind {
                TypeDeclarationKind::Variant { .. } => "variant",
                TypeDeclarationKind::Record { .. } => "record",
                TypeDeclarationKind::Class { .. } => "class",
                TypeDeclarationKind::Resource { .. } => "resource",
            },
            declaration.stable_id,
            declaration.name
        )
        .expect("writing to String cannot fail");
        for (index, parameter) in declaration.type_parameters.iter().enumerate() {
            if index != 0 {
                output.push(',');
            }
            output.push_str(&parameter.name);
        }
        output.push_str(">\n");
        match &declaration.kind {
            TypeDeclarationKind::Variant { cases } => {
                for case in cases {
                    write!(
                        output,
                        "{} {} {}",
                        case_index(cases, case),
                        case.stable_id,
                        case.name
                    )
                    .expect("writing to String cannot fail");
                    for field in &case.fields {
                        write!(output, " {}:{}:{}", field.stable_id, field.name, field.ty)
                            .expect("writing to String cannot fail");
                    }
                    output.push('\n');
                }
            }
            TypeDeclarationKind::Record { fields } => {
                for field in fields {
                    writeln!(
                        output,
                        "field {}:{}:{}",
                        field.stable_id, field.name, field.ty
                    )
                    .expect("writing to String cannot fail");
                }
            }
            TypeDeclarationKind::Class { .. } | TypeDeclarationKind::Resource { .. } => {
                unreachable!("the ordinary prelude contains only variants and records")
            }
        }
    }
    output.into_bytes()
}

pub(crate) fn digest_v1() -> [u8; 32] {
    Sha256::digest(contract_bytes_v1()).into()
}

pub(crate) fn digest_v2() -> [u8; 32] {
    Sha256::digest(contract_bytes_v2()).into()
}

pub(crate) fn digest_v3() -> [u8; 32] {
    Sha256::digest(contract_bytes_v3()).into()
}
pub(crate) fn digest_v4() -> [u8; 32] {
    Sha256::digest(contract_bytes_v4()).into()
}
pub(crate) fn digest_v5() -> [u8; 32] {
    Sha256::digest(contract_bytes_v5()).into()
}

pub(crate) fn digest_text_v1() -> String {
    digest_text(digest_v1())
}

pub(crate) fn digest_text_v2() -> String {
    digest_text(digest_v2())
}

pub(crate) fn digest_text_v3() -> String {
    digest_text(digest_v3())
}
pub(crate) fn digest_text_v4() -> String {
    digest_text(digest_v4())
}
pub(crate) fn digest_text_v5() -> String {
    digest_text(digest_v5())
}

pub(crate) fn program_uses_box(program: &dyn ProgramSource) -> bool {
    fn function_uses_box(function: &crate::ast::Function) -> bool {
        crate::box_ops::wrapper_by_id(&function.stable_id).is_some()
            || function
                .requires
                .iter()
                .chain(std::iter::once(&function.body))
                .chain(&function.ensures)
                .any(|expression| {
                    let mut found = false;
                    expression.visit_calls(&mut |name, _| {
                        found |= crate::box_ops::by_name(name).is_some()
                    });
                    found
                })
    }
    program.module_uses().iter().any(|module_use| module_use.kind == ModuleUseKind::Function && module_use.target_module == crate::box_ops::MODULE && crate::box_ops::wrapper_by_id(&module_use.persistent_id).is_some())
        || program.functions().profile_iter().any(function_uses_box)
        || program.types().iter().any(|declaration| matches!(&declaration.kind, TypeDeclarationKind::Class { methods, .. } if methods.iter().any(function_uses_box)))
}

fn vec_v3_op(op: crate::vec_ops::VecOp) -> bool {
    matches!(
        op,
        crate::vec_ops::VecOp::ReserveExact
            | crate::vec_ops::VecOp::Set
            | crate::vec_ops::VecOp::Clear
    )
}

pub(crate) fn program_uses_vec_v3(program: &dyn ProgramSource) -> bool {
    fn function_uses_vec_v3(function: &crate::ast::Function) -> bool {
        crate::vec_ops::wrapper_by_id(&function.stable_id).is_some_and(vec_v3_op)
            || function
                .requires
                .iter()
                .chain(std::iter::once(&function.body))
                .chain(&function.ensures)
                .any(|expression| {
                    let mut found = false;
                    expression.visit_calls(&mut |name, _| {
                        found |= crate::vec_ops::by_name(name).is_some_and(vec_v3_op);
                    });
                    found
                })
    }

    program.module_uses().iter().any(|module_use| {
        module_use.kind == ModuleUseKind::Function
            && module_use.target_module == crate::vec_ops::MODULE
            && crate::vec_ops::wrapper_by_id(&module_use.persistent_id).is_some_and(vec_v3_op)
    }) || program.functions().profile_iter().any(function_uses_vec_v3)
        || program.types().iter().any(|declaration| {
            matches!(
                &declaration.kind,
                TypeDeclarationKind::Class { methods, .. }
                    if methods.iter().any(function_uses_vec_v3)
            )
        })
}

pub(crate) fn program_uses_vec(program: &dyn ProgramSource) -> bool {
    fn type_uses_vec(ty: &Type) -> bool {
        let mut pending = vec![ty];
        while let Some(ty) = pending.pop() {
            if let Type::Named { name, arguments } = ty {
                if name == "Vec" {
                    return true;
                }
                pending.extend(arguments);
            }
        }
        false
    }

    fn function_uses_vec(function: &crate::ast::Function) -> bool {
        if type_uses_vec(&function.return_type)
            || function.params.iter().any(|param| type_uses_vec(&param.ty))
        {
            return true;
        }
        let mut found = false;
        for expression in function
            .requires
            .iter()
            .chain(std::iter::once(&function.body))
            .chain(&function.ensures)
        {
            expression.visit_calls(&mut |name, _| {
                found |= crate::vec_ops::by_name(name).is_some()
                    || name == crate::construction_fusion::partition::NAME;
            });
        }
        found
    }

    program.types().iter().any(|declaration| {
        declaration.extends.as_ref().is_some_and(type_uses_vec)
            || match &declaration.kind {
                TypeDeclarationKind::Resource { .. } => false,
                TypeDeclarationKind::Record { fields } => {
                    fields.iter().any(|field| type_uses_vec(&field.ty))
                }
                TypeDeclarationKind::Variant { cases } => cases
                    .iter()
                    .flat_map(|case| &case.fields)
                    .any(|field| type_uses_vec(&field.ty)),
                TypeDeclarationKind::Class { fields, methods } => {
                    fields.iter().any(|field| type_uses_vec(&field.ty))
                        || methods.iter().any(function_uses_vec)
                }
            }
    }) || program.functions().profile_iter().any(function_uses_vec)
}

#[cfg(test)]
pub(crate) fn source_uses_vec(source: &str) -> bool {
    let Ok(program) = crate::parse(source, "<prelude-selection>") else {
        return false;
    };
    program_uses_vec(&program)
}

/// Select the contract before doing any work to materialize or hash it.
#[derive(Clone, Copy)]
pub(crate) struct Selection {
    pub(crate) schema: &'static str,
    build: fn() -> Vec<u8>,
}

impl Selection {
    pub(crate) const V1: Self = Self::new(SCHEMA_V1, contract_bytes_v1);
    pub(crate) const V10: Self = Self::new(SCHEMA_V10, contract_bytes_v10);
    pub(crate) const V11: Self = Self::new(SCHEMA_V11, contract_bytes_v11);

    const fn new(schema: &'static str, build: fn() -> Vec<u8>) -> Self {
        Self { schema, build }
    }

    pub(crate) fn contract(self) -> (&'static str, Vec<u8>) {
        (self.schema, (self.build)())
    }

    /// A receiver lists exactly the schemas in its compatibility contract,
    /// oldest first. Unknown or newer versions never enter the selection.
    pub(crate) fn retain_newest(self, selected: &mut Option<Self>, supported: &[&str]) {
        let rank = |item: Self| supported.iter().position(|&schema| schema == item.schema);
        if rank(self) > selected.and_then(rank) {
            *selected = Some(self);
        }
    }

    pub(crate) fn with_digest(self) -> (&'static str, Vec<u8>, String) {
        let (schema, bytes) = self.contract();
        let digest = contract_digest(&bytes);
        (schema, bytes, digest)
    }
}

pub(crate) fn select_source(source: &str) -> Selection {
    match crate::parse(source, "<prelude-selection>") {
        Ok(program) => select(&program),
        Err(_) => Selection::V1,
    }
}

#[cfg(test)]
pub(crate) fn selected_for_source(source: &str) -> (&'static str, Vec<u8>, String) {
    select_source(source).with_digest()
}

#[cfg(test)]
pub(crate) fn selected_for_program(program: &dyn ProgramSource) -> (&'static str, Vec<u8>, String) {
    select(program).with_digest()
}

pub(crate) fn select(program: &dyn ProgramSource) -> Selection {
    let (sort_keys, static_text, string_slots) = sort_keys::selection(program);
    if crate::vec_ops::pop::source_uses(program) {
        Selection::new(SCHEMA_V21, self::vec_pop::contract_bytes)
    } else if crate::vec_ops::nested::source_uses(program) {
        Selection::new(SCHEMA_V20, self::nested_vec::contract_bytes)
    } else if crate::vec_ops::field_update::source_uses(program) {
        Selection::new(SCHEMA_V19, self::field_update::contract_bytes)
    } else if crate::vec_ops::field_unique::source_uses(program) {
        Selection::new(SCHEMA_V18, self::field_unique::contract_bytes)
    } else if string_slots {
        Selection::new(SCHEMA_V17, self::string_slots::contract_bytes)
    } else if static_text {
        Selection::new(SCHEMA_V16, self::static_text::contract_bytes)
    } else if sort_keys {
        Selection::new(SCHEMA_V15, sort_keys::contract_bytes)
    } else if owned_leaf::program_uses(program) {
        Selection::new(SCHEMA_V14, owned_leaf::contract_bytes)
    } else if crate::map_ops::program_uses(program) {
        Selection::new(SCHEMA_V13, contract_bytes_v13)
    } else if crate::vec_ops::program_uses_sort(program) {
        Selection::new(SCHEMA_V12, contract_bytes_v12)
    } else if crate::source_verify::program_uses_record_iterator(program) {
        Selection::V11
    } else if crate::stdin_stream_ops::program_uses(program) {
        Selection::V10
    } else if crate::list_ops::program_uses_list(program) {
        Selection::new(SCHEMA_V9, contract_bytes_v9)
    } else if crate::iterator_ops::program_uses_owned_iterator(program) {
        Selection::new(SCHEMA_V8, contract_bytes_v8)
    } else if crate::iterator_ops::program_uses_iterator(program) {
        Selection::new(SCHEMA_V7, contract_bytes_v7)
    } else if crate::vec_ops::program_uses_owned_payload(program) {
        Selection::new(SCHEMA_V6, contract_bytes_v6)
    } else if crate::box_ops::program_uses_owned_payload(program) {
        Selection::new(SCHEMA_V5, contract_bytes_v5)
    } else if program_uses_box(program) {
        Selection::new(SCHEMA_V4, contract_bytes_v4)
    } else if program_uses_vec_v3(program) {
        Selection::new(SCHEMA_V3, contract_bytes_v3)
    } else if program_uses_vec(program) {
        Selection::new(SCHEMA_V2, contract_bytes_v2)
    } else {
        Selection::V1
    }
}

fn case_index(cases: &[VariantCaseDeclaration], case: &VariantCaseDeclaration) -> usize {
    cases
        .iter()
        .position(|candidate| std::ptr::eq(candidate, case))
        .expect("prelude case belongs to its declaration")
}

fn parameter(name: &str) -> TypeParameterDeclaration {
    TypeParameterDeclaration {
        name: name.to_owned(),
        span: Span::default(),
    }
}

fn parameter_type(name: &str) -> Type {
    Type::Named {
        name: name.to_owned(),
        arguments: Vec::new(),
    }
}

fn field(id: &str, name: &str, ty: Type) -> FieldDeclaration {
    FieldDeclaration {
        stable_id: id.to_owned(),
        explicit_id: true,
        name: name.to_owned(),
        name_span: Span::default(),
        ty,
        span: Span::default(),
    }
}

fn case(id: &str, name: &str, fields: Vec<FieldDeclaration>) -> VariantCaseDeclaration {
    VariantCaseDeclaration {
        stable_id: id.to_owned(),
        explicit_id: true,
        name: name.to_owned(),
        name_span: Span::default(),
        fields,
        span: Span::default(),
    }
}

fn option() -> TypeDeclaration {
    base_schema::declaration(&base_schema::OPTION)
}

fn result() -> TypeDeclaration {
    base_schema::declaration(&base_schema::RESULT)
}

fn owned_vec() -> TypeDeclaration {
    TypeDeclaration {
        stable_id: VEC_ID.to_owned(),
        explicit_id: true,
        name: "Vec".to_owned(),
        name_span: Span::default(),
        type_parameters: vec![parameter("T")],
        kind: TypeDeclarationKind::Record { fields: Vec::new() },
        extends: None,
        invariants: None,
        span: Span::default(),
    }
}

fn owned_box() -> TypeDeclaration {
    TypeDeclaration {
        stable_id: BOX_ID.to_owned(),
        explicit_id: true,
        name: "Box".to_owned(),
        name_span: Span::default(),
        type_parameters: vec![parameter("T")],
        kind: TypeDeclarationKind::Record { fields: Vec::new() },
        extends: None,
        invariants: None,
        span: Span::default(),
    }
}

fn owned_iter() -> TypeDeclaration {
    let mut declaration = owned_vec();
    declaration.stable_id = crate::iterator_ops::ITER_ID.into();
    declaration.name = "Iter".into();
    declaration
}
fn iter_step() -> TypeDeclaration {
    TypeDeclaration {
        stable_id: crate::iterator_ops::STEP_ID.into(),
        explicit_id: true,
        name: "IterStep".into(),
        name_span: Span::default(),
        type_parameters: vec![parameter("T")],
        kind: TypeDeclarationKind::Variant {
            cases: vec![
                case(crate::iterator_ops::DONE_ID, "Done", Vec::new()),
                case(
                    crate::iterator_ops::YIELD_ID,
                    "Yield",
                    vec![
                        field(crate::iterator_ops::ITEM_ID, "item", parameter_type("T")),
                        field(
                            crate::iterator_ops::REST_ID,
                            "rest",
                            Type::Named {
                                name: "Iter".into(),
                                arguments: vec![parameter_type("T")],
                            },
                        ),
                    ],
                ),
            ],
        },
        extends: None,
        invariants: None,
        span: Span::default(),
    }
}

fn immutable_list() -> TypeDeclaration {
    let mut declaration = owned_vec();
    declaration.stable_id = crate::list_ops::LIST_ID.into();
    declaration.name = "List".into();
    declaration
}

fn list_step() -> TypeDeclaration {
    TypeDeclaration {
        stable_id: crate::list_ops::STEP_ID.into(),
        explicit_id: true,
        name: "ListStep".into(),
        name_span: Span::default(),
        type_parameters: vec![parameter("T")],
        kind: TypeDeclarationKind::Variant {
            cases: vec![
                case(crate::list_ops::NIL_CASE_ID, "Nil", Vec::new()),
                case(
                    crate::list_ops::CONS_CASE_ID,
                    "Cons",
                    vec![
                        field(crate::list_ops::HEAD_ID, "head", parameter_type("T")),
                        field(
                            crate::list_ops::TAIL_ID,
                            "tail",
                            Type::Named {
                                name: "List".into(),
                                arguments: vec![parameter_type("T")],
                            },
                        ),
                    ],
                ),
            ],
        },
        extends: None,
        invariants: None,
        span: Span::default(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn fixed_identity_patterns_match_the_addressable_runtime_storage() {
        assert_eq!(super::VEC_ID, super::VEC_PATTERN_ID);
        assert_eq!(super::BOX_ID, super::BOX_PATTERN_ID);
        assert_eq!(super::VEC_ID.as_ptr(), super::VEC_ID_STORAGE.as_ptr());
        assert_eq!(super::BOX_ID.as_ptr(), super::BOX_ID_STORAGE.as_ptr());
    }

    use super::*;

    #[test]
    fn selection_builds_once_and_hashes_the_returned_bytes() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static BUILDS: AtomicUsize = AtomicUsize::new(0);
        let selection = Selection::new(SCHEMA_V19, || {
            BUILDS.fetch_add(1, Ordering::Relaxed);
            field_update::contract_bytes()
        });
        assert_eq!(selection.schema, SCHEMA_V19);
        assert_eq!(BUILDS.load(Ordering::Relaxed), 0);
        let (_, bytes, digest) = selection.with_digest();
        assert_eq!(BUILDS.load(Ordering::Relaxed), 1);
        let mut expected = String::from("sha256:");
        for byte in Sha256::digest(&bytes) {
            write!(expected, "{byte:02x}").unwrap();
        }
        assert_eq!(digest, expected);
        assert_eq!(
            digest,
            "sha256:3b07a9f6e0b96f25af92a2b9a076e424c5acf430dd4ec98f12217744b7bd1a05"
        );
    }

    #[test]
    fn contract_upgrade_changes_only_the_exact_header_across_decimal_widths() {
        let bytes = format!("{SCHEMA_V9}\nbody {SCHEMA_V9} λ\n").into_bytes();
        assert_eq!(
            advance_contract(bytes.clone(), SCHEMA_V9, SCHEMA_V10),
            format!("{SCHEMA_V10}\nbody {SCHEMA_V9} λ\n")
        );
        assert!(
            std::panic::catch_unwind(|| advance_contract(bytes, SCHEMA_V8, SCHEMA_V10)).is_err()
        );
    }

    #[test]
    fn adding_vec_changes_the_bound_digest_without_reinterpreting_the_legacy_contract() {
        assert_eq!(
            String::from_utf8(contract_bytes_v1()).unwrap(),
            "semaprax.prelude.v1\nvariant core.option Option<T>\n0 core.option.none None\n1 core.option.some Some core.option.some.value:value:T\nvariant core.result Result<T,E>\n0 core.result.ok Ok core.result.ok.value:value:T\n1 core.result.err Err core.result.err.error:error:E\n"
        );
        assert_eq!(
            digest_text_v1(),
            "sha256:d37bad7e3911669bbf2c66b25c8b31d5c2e36eb181cc54fdc86c3a49a8fb9c5e"
        );
        assert_ne!(digest_v1(), digest_v2());
        assert_eq!(
            digest_text_v2(),
            "sha256:ee05c5fc884e558eee9dc89f351af530494bebecaff940081cfae3b9ce805291"
        );
        assert_eq!(
            String::from_utf8(contract_bytes_v2()).unwrap(),
            "semaprax.prelude.v2\nvariant core.option Option<T>\n0 core.option.none None\n1 core.option.some Some core.option.some.value:value:T\nvariant core.result Result<T,E>\n0 core.result.ok Ok core.result.ok.value:value:T\n1 core.result.err Err core.result.err.error:error:E\nrecord core.vec Vec<T>\nelements i64,i32,u8,usize,char,f32,f64,bool\noperation core.vec.with-capacity vec_with_capacity <T>(value:usize)->own:Vec<T>\noperation core.vec.push vec_push <T>(own:Vec<T>,value:T)->own:Vec<T>\noperation core.vec.len vec_len <T>(borrow:Vec<T>)->value:usize\noperation core.vec.capacity vec_capacity <T>(borrow:Vec<T>)->value:usize\noperation core.vec.get vec_get <T>(borrow:Vec<T>,value:usize)->value:T\nlimit max_capacity 8192\nstatus semaprax.vec.v1 push_full:1 get_out_of_bounds:2 allocation_failure:3\n"
        );
        assert_eq!(
            digest_text_v3(),
            "sha256:7df663ea708bfbb4c8b98a07607d992ac01b2b1a1942505c9fb305a43fc93938"
        );
        assert_eq!(
            String::from_utf8(contract_bytes_v3()).unwrap(),
            "semaprax.prelude.v3\nvariant core.option Option<T>\n0 core.option.none None\n1 core.option.some Some core.option.some.value:value:T\nvariant core.result Result<T,E>\n0 core.result.ok Ok core.result.ok.value:value:T\n1 core.result.err Err core.result.err.error:error:E\nrecord core.vec Vec<T>\nelements i64,i32,u8,usize,char,f32,f64,bool\noperation core.vec.with-capacity vec_with_capacity <T>(value:usize)->own:Vec<T>\noperation core.vec.push vec_push <T>(own:Vec<T>,value:T)->own:Vec<T>\noperation core.vec.len vec_len <T>(borrow:Vec<T>)->value:usize\noperation core.vec.capacity vec_capacity <T>(borrow:Vec<T>)->value:usize\noperation core.vec.get vec_get <T>(borrow:Vec<T>,value:usize)->value:T\nlimit max_capacity 8192\nstatus semaprax.vec.v1 push_full:1 get_out_of_bounds:2 allocation_failure:3\noperation core.vec.reserve-exact vec_reserve_exact <T>(own:Vec<T>,value:usize)->own:Vec<T>\noperation core.vec.set vec_set <T>(own:Vec<T>,value:usize,value:T)->own:Vec<T>\noperation core.vec.clear vec_clear <T>(own:Vec<T>)->own:Vec<T>\nrule reserve_exact target_capacity=max(old_capacity,length+additional) overflow_or_above_max_or_allocation_failure=semaprax.vec.v1:3\nrule set index_out_of_bounds=semaprax.vec.v1:2\nrule clear length=0 capacity=old_capacity\nrule successful_owner_mutation generation=next\n"
        );
        assert!(!source_uses_vec("module test.scalar; fn main()->i64{0}"));
        assert!(!source_uses_vec(
            "module test.text; fn main()->string{\"Vec<i64> vec_push\"}"
        ));
        assert!(!source_uses_vec(
            "module test.names; fn main()->i64{let vec_len=1; let vec_push=2; if vec_len < vec_push { vec_len } else { vec_push }}"
        ));
        assert!(source_uses_vec(
            "module test.vec; fn main()->Vec<i64>{vec_with_capacity<i64>(1usize)}"
        ));
        assert_eq!(
            selected_for_source(
                "module test.old_vec; fn main()->Vec<i64>{vec_with_capacity<i64>(1usize)}"
            )
            .0,
            SCHEMA_V2
        );
        assert_eq!(
            selected_for_source(
                "module test.new_vec; fn main()->Vec<i64>{let mut v=vec_with_capacity<i64>(1usize);v=vec_clear<i64>(v);v}"
            )
            .0,
            SCHEMA_V3
        );
        assert_eq!(
            selected_for_source(
                "module test.imported; use function @id(\"std.collections.vec.clear\") from std.collections as wipe; fn wipe_once(values: own Vec<i64>)->Vec<i64>{wipe<i64>(values)}"
            )
            .0,
            SCHEMA_V3
        );
        assert_eq!(
            selected_for_source(
                "module test.imported_old; use function @id(\"std.collections.vec.push\") from std.collections as append; fn append_once(values: own Vec<i64>)->Vec<i64>{append<i64>(values,1)}"
            )
            .0,
            SCHEMA_V2
        );
        assert_eq!(
            selected_for_source(
                "module test.imported_spoof; use function @id(\"std.collections.vec.clear\") from user.collections as wipe; fn wipe_once(values: own Vec<i64>)->Vec<i64>{wipe<i64>(values)}"
            )
            .0,
            SCHEMA_V2
        );
    }

    #[test]
    fn box_selects_exact_additive_v4_without_reinterpreting_authored_box() {
        let contract = String::from_utf8(contract_bytes_v4()).unwrap();
        assert!(contract.starts_with("semaprax.prelude.v4\n"));
        for fact in [
            "record core.box Box<T>",
            "operation core.box.new box_new <T>(value:T)->own:Box<T>",
            "operation core.box.get box_get <T>(borrow:Box<T>)->value:T",
            "operation core.box.into-inner box_into_inner <T>(own:Box<T>)->value:T",
            "limit max_live_allocations 4096",
            "status semaprax.box.v1 allocation_failure:1",
            "operation core.vec.clear vec_clear",
            "rule successful_owner_mutation generation=next",
        ] {
            assert!(contract.contains(fact), "missing {fact}");
        }
        assert_eq!(
            digest_text_v4(),
            "sha256:04d6c7bcff11395cfe72c429f6cf1b076f766fdbabba423edbb02e1692d1fd89"
        );
        assert_eq!(selected_for_source("module test.box;@id(\"app.main\") fn main()->i64{box_into_inner<i64>(box_new<i64>(1))}").0,SCHEMA_V4);
        assert_eq!(selected_for_source("module test.mixed;@id(\"app.main\") fn main()->i64{let mut v=vec_with_capacity<i64>(0usize);v=vec_clear<i64>(v);box_into_inner<i64>(box_new<i64>(1))}").0,SCHEMA_V4);
        assert_eq!(selected_for_source("module test.imported;use function @id(\"std.mem.box.new\") from std.mem as new;@id(\"app.main\") fn main()->i64{let value=new<i64>(1);0}").0,SCHEMA_V4);
        assert_eq!(selected_for_source("module test.spoof;use function @id(\"std.mem.box.new\") from user.mem as new;@id(\"app.main\") fn main()->i64{let value=new<i64>(1);0}").0,SCHEMA_V1);
        assert_eq!(selected_for_source("module test.legacy;@id(\"legacy.box\") record Box<T>{@id(\"legacy.box.value\") value:T,}@id(\"app.main\") fn main()->i64{0}").0,SCHEMA_V1);
    }

    #[test]
    fn iterator_contract_is_additive_v7_and_keeps_v4_frozen() {
        let contract = String::from_utf8(contract_bytes_v7()).unwrap();
        assert_eq!(
            contract.as_bytes(),
            include_bytes!("../tests/fixtures/prelude-v7.contract")
        );
        assert!(contract.starts_with("semaprax.prelude.v7\n"));
        for fact in [
            "record core.iter Iter<T>",
            "representation core.iter opaque logical:Vec<T>,cursor:usize",
            "variant core.iter-step IterStep<T>",
            "0 core.iter-step.done Done",
            "1 core.iter-step.yield Yield core.iter-step.yield.item:item:T core.iter-step.yield.rest:rest:Iter<T>",
            "operation core.vec.into-iter vec_into_iter <T>(own:Vec<T>)->own:Iter<T>",
            "operation core.iter.next iter_next <T>(own:Iter<T>)->own:IterStep<T>",
            "cleanup_plan semaprax.cleanup-plan.v10",
        ] {
            assert!(contract.contains(fact), "missing {fact}");
        }
        assert_eq!(
            digest_text_v4(),
            "sha256:04d6c7bcff11395cfe72c429f6cf1b076f766fdbabba423edbb02e1692d1fd89"
        );
        assert_eq!(
            digest_text_v7(),
            "sha256:b19b2ff6923513d3fbf9e42666e3d9e11638fc01abe839a9b69334f8cf80d4dc"
        );
    }
}
