### String payloads and error propagation

- `Option<string>` and `Result<i64, string>` carry messages; any Copy scalar may
  pair with `string`. `match` and `if let` consume them (`match borrow` reads a
  named value); parameters take `own` or `borrow`, also chosen from the body; `?` propagates the same error
  type, also inside `return Ok(f(n)?);`, but not in a loop. Not in fields or Project
  signatures, nor `?` while an owned `string` made earlier or passed in is live
  (`SPX-T218`): apply `?` first, or take `borrow str`. In a function that returns
  `Result<string, i64>`, `let v = f(n)?;` of a `Result<i64, i64>` has neither limit
  ([Owned Prelude Strings](OWNED-PRELUDE-STRINGS-V1.md)).
