//! Core Wasm status instructions shared by the private component adapters.

use super::{aggregate, write_bytes, write_i64, write_u32, I32};

pub(super) const CONTRACT_DOMAIN: &str = "semaprax.contract.v1";
pub(super) const ARITHMETIC_DOMAIN: &str = "semaprax.arithmetic.v1";

pub(super) fn active_data(output: &mut Vec<u8>, offset: i32, bytes: &[u8]) {
    output.push(0x00);
    output.push(0x41);
    write_u32(output, offset as u32);
    output.push(0x0b);
    write_bytes(output, bytes);
}

const CONTRACT_REQUIRES: i32 = status_word(1, 1);
const CONTRACT_ENSURES: i32 = status_word(1, 2);
const ARITHMETIC_BASE: i32 = status_word(2, 0);

const fn status_word(class: i32, code: i32) -> i32 {
    (class << 24) | code
}

pub(super) fn emit_normalized_status_preserving_invalid_tag(output: &mut Vec<u8>, status: u32) {
    output.push(0x20);
    write_u32(output, status);
    output.push(0x41);
    write_i64(output, i64::from(aggregate::STATUS_INTERNAL_INVALID_TAG));
    output.extend([0x46, 0x04, I32, 0x41]);
    write_i64(output, i64::from(aggregate::STATUS_INTERNAL_INVALID_TAG));
    output.push(0x05);
    emit_normalized_status(output, status);
    output.push(0x0b);
}

pub(super) fn emit_normalized_status(output: &mut Vec<u8>, status: u32) {
    output.push(0x20);
    write_u32(output, status);
    output.extend([0x41, 0x01, 0x4e, 0x20]);
    write_u32(output, status);
    output.push(0x41);
    write_i64(output, i64::from(aggregate::STATUS_NEG_OVERFLOW));
    output.extend([0x4c, 0x71, 0x04, I32, 0x41]);
    write_i64(output, i64::from(ARITHMETIC_BASE));
    output.push(0x20);
    write_u32(output, status);
    output.extend([0x72, 0x05]);
    emit_normalized_contract_status(output, status);
    output.push(0x0b);
}

pub(super) fn emit_normalized_contract_status(output: &mut Vec<u8>, status: u32) {
    output.push(0x20);
    write_u32(output, status);
    output.push(0x41);
    write_i64(output, i64::from(aggregate::STATUS_REQUIRES_FALSE));
    output.extend([0x46, 0x04, I32, 0x41]);
    write_i64(output, i64::from(CONTRACT_REQUIRES));
    output.extend([0x05, 0x20]);
    write_u32(output, status);
    output.push(0x41);
    write_i64(output, i64::from(aggregate::STATUS_ENSURES_FALSE));
    output.extend([0x46, 0x04, I32, 0x41]);
    write_i64(output, i64::from(CONTRACT_ENSURES));
    output.extend([0x05, 0x41]);
    write_i64(output, i64::from(aggregate::STATUS_INTERNAL_INVALID_TAG));
    output.extend([0x0b, 0x0b]);
}

pub(super) fn emit_status_fields(output: &mut Vec<u8>, status: u32, base: i32) {
    // domain pointer
    output.push(0x41);
    write_i64(output, i64::from(base));
    output.push(0x20);
    write_u32(output, status);
    output.extend([
        0x41, 0x18, 0x76, 0x41, 0x01, 0x46, 0x04, I32, 0x41, 0x00, 0x05, 0x41,
    ]);
    write_i64(output, 32);
    output.extend([0x0b, 0x36, 0x02, 0x00]);
    // domain length
    output.push(0x41);
    write_i64(output, i64::from(base + 4));
    output.push(0x20);
    write_u32(output, status);
    output.extend([0x41, 0x18, 0x76, 0x41, 0x01, 0x46, 0x04, I32, 0x41]);
    write_i64(output, CONTRACT_DOMAIN.len() as i64);
    output.extend([0x05, 0x41]);
    write_i64(output, ARITHMETIC_DOMAIN.len() as i64);
    output.extend([0x0b, 0x36, 0x02, 0x00]);
    emit_status_code_class_and_retryable(output, status, base);
}

pub(super) fn emit_contract_status_fields(output: &mut Vec<u8>, status: u32, base: i32) {
    store_i32_const(output, base, 0);
    store_i32_const(output, base + 4, CONTRACT_DOMAIN.len() as i32);
    emit_status_code_class_and_retryable(output, status, base);
}

fn emit_status_code_class_and_retryable(output: &mut Vec<u8>, status: u32, base: i32) {
    // code and class
    output.push(0x41);
    write_i64(output, i64::from(base + 8));
    output.push(0x20);
    write_u32(output, status);
    output.push(0x41);
    write_i64(output, 0x00ff_ffff);
    output.extend([0x71, 0x36, 0x02, 0x00]);
    output.push(0x41);
    write_i64(output, i64::from(base + 12));
    output.push(0x20);
    write_u32(output, status);
    output.extend([0x41, 0x18, 0x76, 0x3a, 0x00, 0x00]);
    // retryable = some(false)
    store_i32_byte_const(output, base + 13, 1);
    store_i32_byte_const(output, base + 14, 0);
}

pub(super) fn store_i32_const(output: &mut Vec<u8>, address: i32, value: i32) {
    output.push(0x41);
    write_i64(output, i64::from(address));
    output.push(0x41);
    write_i64(output, i64::from(value));
    output.extend([0x36, 0x02, 0x00]);
}

pub(super) fn store_i32_byte_const(output: &mut Vec<u8>, address: i32, value: i32) {
    output.push(0x41);
    write_i64(output, i64::from(address));
    output.push(0x41);
    write_i64(output, i64::from(value));
    output.extend([0x3a, 0x00, 0x00]);
}
