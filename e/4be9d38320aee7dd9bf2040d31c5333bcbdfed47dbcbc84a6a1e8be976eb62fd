//! Compiler-owned operations over non-escaping borrowed UTF-8 `str` views.
//!
//! These operations are deliberately distinct from the owned `string`
//! operations. They never allocate, clone, consume, retain, or return their
//! borrowed inputs. Calls resolve through reserved `core.str.*` identities so
//! every semantic consumer sees an ordinary monomorphic call with explicit
//! borrow ownership.

use crate::ast::{Param, ParamMode, Span, Type};
use crate::hir::{OwnershipMode, ResolvedParam, ResolvedType, ValueId};

pub(crate) const LEN_BYTES_NAME: &str = "str_len_bytes";
pub(crate) const IS_EMPTY_NAME: &str = "str_is_empty";
pub(crate) const STARTS_WITH_NAME: &str = "str_starts_with";
pub(crate) const CONTAINS_NAME: &str = "str_contains";
pub(crate) const BYTE_AT_NAME: &str = "str_byte_at";
pub(crate) const CHAR_AT_NAME: &str = "str_char_at";

pub(crate) const LEN_BYTES_ID: &str = "core.str.len_bytes";
pub(crate) const IS_EMPTY_ID: &str = "core.str.is_empty";
pub(crate) const STARTS_WITH_ID: &str = "core.str.starts_with";
pub(crate) const CONTAINS_ID: &str = "core.str.contains";
pub(crate) const BYTE_AT_ID: &str = "core.str.byte-at";
pub(crate) const CHAR_AT_ID: &str = "core.str.char-at";

/// Per-root length bound for borrowed UTF-8 input. The invocation boundary
/// combines text and arbitrary-byte roots under the shared Useful Data
/// cumulative budget; derived and forwarded views do not recharge it.
pub(crate) const MAX_BORROWED_STR_BYTES: usize = 65_536;

/// Search exact authenticated UTF-8 bytes without a length-sized prefix table.
/// Foreign-root limits belong to invocation admission; forwarded owned views
/// retain their actual extent. Embedded NUL and locale never affect matching.
pub(crate) fn contains(value: &str, needle: &str) -> bool {
    value.contains(needle)
}

/// Decode the Unicode scalar that starts at `offset`, reading at most four
/// bytes. `None` is an offset at or past the end, or inside a scalar.
pub(crate) fn char_at(bytes: &[u8], offset: u64) -> Option<char> {
    let rest = bytes.get(usize::try_from(offset).ok()?..)?;
    let width = match rest.first()? {
        0x00..=0x7f => 1,
        0x80..=0xbf => return None,
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xff => 4,
    };
    std::str::from_utf8(rest.get(..width)?).ok()?.chars().next()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StrOp {
    LenBytes,
    IsEmpty,
    StartsWith,
    Contains,
    /// Total UTF-8 byte read without allocating a view or owned String.
    ByteAt,
    /// Checked decode of the scalar at a byte offset. It is the only operation
    /// here that fails: `semaprax.convert.v1` code 1.
    CharAt,
}

impl StrOp {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::LenBytes => LEN_BYTES_NAME,
            Self::IsEmpty => IS_EMPTY_NAME,
            Self::StartsWith => STARTS_WITH_NAME,
            Self::Contains => CONTAINS_NAME,
            Self::ByteAt => BYTE_AT_NAME,
            Self::CharAt => CHAR_AT_NAME,
        }
    }

    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::LenBytes => LEN_BYTES_ID,
            Self::IsEmpty => IS_EMPTY_ID,
            Self::StartsWith => STARTS_WITH_ID,
            Self::Contains => CONTAINS_ID,
            Self::ByteAt => BYTE_AT_ID,
            Self::CharAt => CHAR_AT_ID,
        }
    }

    pub(crate) const fn arity(self) -> usize {
        match self {
            Self::LenBytes | Self::IsEmpty => 1,
            Self::StartsWith | Self::Contains | Self::ByteAt | Self::CharAt => 2,
        }
    }

    pub(crate) const fn param_names(self) -> &'static [&'static str] {
        match self {
            Self::LenBytes | Self::IsEmpty => &["value"],
            Self::StartsWith => &["value", "prefix"],
            Self::Contains => &["value", "needle"],
            Self::ByteAt => &["value", "index"],
            Self::CharAt => &["value", "offset"],
        }
    }

    pub(crate) fn param_types(self) -> &'static [ResolvedType] {
        match self {
            Self::LenBytes | Self::IsEmpty => &[ResolvedType::Str],
            Self::StartsWith | Self::Contains => &[ResolvedType::Str, ResolvedType::Str],
            Self::ByteAt | Self::CharAt => &[ResolvedType::Str, ResolvedType::Usize],
        }
    }

    pub(crate) fn return_type(self) -> ResolvedType {
        match self {
            Self::LenBytes => ResolvedType::I64,
            Self::ByteAt => crate::byte_ops::ByteOp::Get.return_type(),
            Self::CharAt => ResolvedType::Char,
            Self::IsEmpty | Self::StartsWith | Self::Contains => ResolvedType::Bool,
        }
    }

    pub(crate) fn ast_return_type(self) -> Type {
        match self {
            Self::LenBytes => Type::I64,
            Self::ByteAt => crate::byte_ops::ByteOp::Get.ast_return_type(),
            Self::CharAt => Type::Char,
            Self::IsEmpty | Self::StartsWith | Self::Contains => Type::Bool,
        }
    }
}

pub(crate) fn by_name(name: &str) -> Option<StrOp> {
    match name {
        LEN_BYTES_NAME => Some(StrOp::LenBytes),
        IS_EMPTY_NAME => Some(StrOp::IsEmpty),
        STARTS_WITH_NAME => Some(StrOp::StartsWith),
        CONTAINS_NAME => Some(StrOp::Contains),
        BYTE_AT_NAME => Some(StrOp::ByteAt),
        CHAR_AT_NAME => Some(StrOp::CharAt),
        _ => None,
    }
}

pub(crate) fn by_id(id: &str) -> Option<StrOp> {
    match id {
        LEN_BYTES_ID => Some(StrOp::LenBytes),
        IS_EMPTY_ID => Some(StrOp::IsEmpty),
        STARTS_WITH_ID => Some(StrOp::StartsWith),
        CONTAINS_ID => Some(StrOp::Contains),
        BYTE_AT_ID => Some(StrOp::ByteAt),
        CHAR_AT_ID => Some(StrOp::CharAt),
        _ => None,
    }
}

pub(crate) fn resolved_params(op: StrOp) -> Vec<ResolvedParam> {
    op.param_names()
        .iter()
        .zip(op.param_types())
        .enumerate()
        .map(|(index, (name, ty))| ResolvedParam {
            id: ValueId::intrinsic_parameter(op.id(), index),
            name: (*name).to_owned(),
            ownership: if *ty == ResolvedType::Str {
                OwnershipMode::Borrow
            } else {
                OwnershipMode::Value
            },
            ty: ty.clone(),
            span: Span::default(),
        })
        .collect()
}

pub(crate) fn ast_params(op: StrOp) -> Vec<Param> {
    op.param_names()
        .iter()
        .zip(op.param_types())
        .map(|(name, ty)| Param {
            name: (*name).to_owned(),
            mode: if *ty == ResolvedType::Str {
                ParamMode::Borrow
            } else {
                ParamMode::Value
            },
            ty: if *ty == ResolvedType::Str {
                Type::Str
            } else {
                Type::Usize
            },
            span: Span::default(),
        })
        .collect()
}

// Closed ABI census for the additional cfg(test) trailing-active preparation.
// No reservation or identity authority is introduced by this numeric constant.
impl StrOp {
    pub(crate) const ID_CALL_CONTROLS: usize = 2 * std::mem::size_of::<Self>() // by-value actual/formal
        + 2 * std::mem::size_of::<Self>() // match scrutinee/receiving sum
        + 2 * std::mem::size_of::<&'static str>(); // return/caller receiver
}
