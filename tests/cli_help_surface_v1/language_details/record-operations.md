### Sorting, updating and checking record vectors

`vec_sort_by<Row>(rows,"priority:desc,arrival:asc")`: 1..8 unique literal keys,
one admitted flat monomorphic record (SPX-T311). Consumes Vec; stable
ties/payload owners. End loans first. Descending swaps operands (signed MIN safe).
vec_sort_owned keeps declaration order. [Sort](EXPLICIT-RECORD-SORT-KEYS-V1.md).

`vec_update_field<Row>(rows,index,value,"count")`: consume/renew Vec, write one
exact Copy scalar. Last arg: literal field name. Invariant-free flat
owned-leaf records only (SPX-T320); usize index, exact RHS type. End field loans. No leaf clone/capacity change. Gate pending:
[contract](OWNED-RECORD-SCALAR-FIELD-UPDATE-V1.md), `help language author:update-field`.

`vec_unique_by<Row>(rows,"id")` -> bool: duplicate check on one literal String or
i64/i32/u8/usize/bool/char field; named own/borrow record Vec (SPX-T319).
Borrows rows; preserves keys/order/generation. Floats, Bytes, paths
and temporaries refuse. [Uniqueness](BORROWED-RECORD-FIELD-UNIQUENESS-V1.md).
