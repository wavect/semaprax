// The caller evaluates both operands before the count check. Never mask a count.
function shiftCount(n) {
  if (n < 0n || n > 63n) throw new rt.Trap("conversion");
  return n;
}
export const words = {
  i64_bit_and: (a, b) => a & b,
  i64_bit_or: (a, b) => a | b,
  i64_bit_xor: (a, b) => a ^ b,
  i64_bit_not: a => ~a,
  i64_shl: (a, b) => BigInt.asIntN(64, a << shiftCount(b)),
  i64_shr: (a, b) => a >> shiftCount(b),
  i64_ushr: (a, b) => BigInt.asIntN(64, BigInt.asUintN(64, a) >> shiftCount(b)),
  i64_min: (a, b) => a < b ? a : b,
  i64_max: (a, b) => a > b ? a : b,
  i64_abs: a => a < 0n ? rt.neg(a) : a,
};
