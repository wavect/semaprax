//! Compiler-owned `i64` bitwise, ordering, magnitude and `char` scalar-value
//! functions and exact `f64` functions
//! (`docs/NUMERIC-FUNCTIONS-V1.md`).
//!
//! They share the String operation table only for dispatch, exactly like the
//! checked integer conversions, and touch no String value. Every operand and
//! result is a copied scalar.

use super::StringOp;

impl StringOp {
    /// `i64` bitwise functions, outside every frozen operation catalog.
    pub(crate) const BITWISE: [Self; 7] = [
        Self::I64BitAnd,
        Self::I64BitOr,
        Self::I64BitXor,
        Self::I64BitNot,
        Self::I64Shl,
        Self::I64Shr,
        Self::I64Ushr,
    ];

    /// `f64` functions that IEEE-754 specifies exactly, so every backend
    /// returns the same value.
    pub(crate) const FLOAT_FUNCTIONS: [Self; 5] = [
        Self::F64Sqrt,
        Self::F64Floor,
        Self::F64Ceil,
        Self::F64Trunc,
        Self::F64Abs,
    ];

    /// `i64` ordering, checked magnitude, and the scalar value of a `char`.
    pub(crate) const INTEGER_FUNCTIONS: [Self; 4] =
        [Self::I64Min, Self::I64Max, Self::I64Abs, Self::I64FromChar];

    pub(crate) fn is_numeric_function(self) -> bool {
        Self::BITWISE.contains(&self)
            || Self::FLOAT_FUNCTIONS.contains(&self)
            || Self::INTEGER_FUNCTIONS.contains(&self)
    }

    /// A shift fails with the checked `semaprax.convert.v1` code 1 when its
    /// count is not a 6-bit value, `0..=63`.
    pub(crate) fn is_shift(self) -> bool {
        matches!(self, Self::I64Shl | Self::I64Shr | Self::I64Ushr)
    }

    /// Operations whose operands and result are scalars that every backend
    /// lowers directly, without a String runtime or host import.
    pub(crate) fn is_direct_scalar(self) -> bool {
        self.is_integer_conversion() || self.is_numeric_function()
    }

    /// Operations whose Core Wasm lowering reads an operand more than once.
    pub(crate) fn needs_wasm_scratch(self) -> bool {
        self.selects_convert_status() || matches!(self, Self::I64Min | Self::I64Max | Self::I64Abs)
    }

    /// Operations that can select the additive Wasm conversion wire status.
    pub(crate) fn selects_convert_status(self) -> bool {
        self.is_integer_conversion() || self.is_shift()
    }
}

pub(super) fn all() -> impl Iterator<Item = StringOp> {
    StringOp::BITWISE
        .into_iter()
        .chain(StringOp::FLOAT_FUNCTIONS)
        .chain(StringOp::INTEGER_FUNCTIONS)
}

pub(super) fn by_name(name: &str) -> Option<StringOp> {
    all().find(|op| op.name() == name)
}

pub(super) fn by_id(id: &str) -> Option<StringOp> {
    all().find(|op| op.id() == id)
}

/// The shared shift semantics; `None` is an out-of-range count.
pub(crate) fn shift(op: StringOp, value: i64, count: i64) -> Option<i64> {
    let count = u32::try_from(count).ok().filter(|count| *count < 64)?;
    match op {
        StringOp::I64Shl => Some(value << count),
        StringOp::I64Shr => Some(value >> count),
        StringOp::I64Ushr => Some(((value as u64) >> count) as i64),
        _ => None,
    }
}
