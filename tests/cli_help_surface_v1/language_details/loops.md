### Loop body details

Loop bodies admit Copy-scalar operations, string literals and `string_*` calls. User
calls declare read-only input or stdout/stderr write effects; take Copy scalars,
flat Copy variants,
borrowed byte slices, named `str`, compiler-owned `borrow Vec<T>` of Copy
scalars, consumed strings and `Vec<string>`; and return scalars, flat Copy
variants, strings or `Vec<string>`. Class methods qualify alike when the class has
only Copy scalar fields. Each iteration releases what it owns.
Matches over Copy scalars or Copy-scalar-payload variants may yield strings
or flat Copy variants, which may be constructed there. A new `Result`, `Option`
or variant with a `string` payload may be made, returned by a call and consumed
by `match` there; one from before the loop may not.
[Copy record collections](COPY-RECORD-COLLECTIONS-V1.md) add flat Copy record
construction, projection and private by-value helpers.
[Any record of Copy scalars](WHILE-LOOPS-V1.md#copy-records-and-generic-calls)
can be built and updated: `p = p with { x: i };`. Other aggregates need
admission; moving an outer owner is `SPX-T252`. Conditions settle temporary
Strings first ([condition lifetime](STRING-CONDITION-LIFETIMES-V1.md)). Copy
variant guards admit checked bool calls/blocks and case/wildcard/or patterns,
need an unguarded fallback and cannot consume an outer owner
([guard profile](GENERAL-LOOP-MATCH-V1.md)). Generic calls such as
`best = larger<i64>(i, best, i > best);` need Copy-scalar type arguments,
parameters and result; spell `vec_*<T>`; other generic calls are `SPX-T252`.
