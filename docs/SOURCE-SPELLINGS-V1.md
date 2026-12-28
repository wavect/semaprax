# Source spellings v1

Status: normative for the shorthand listed here; every row is checked against the compiler by `tests/documentation.rs`.

Audience: coding agents and language users who keep source across compiler versions.

## The promise

- A canonical form, which is what `fmt` prints, keeps being accepted.
- An accepted shorthand in these tables is removed only after at least one
  release that still recognizes it and reports a diagnostic naming the canonical
  form.

So `semaprax fmt` turns code written today into the form with the longest life.
The promise covers spelling. Admission limits, the rules of each form and their
diagnostics stay with the page each row names. A spelling
not listed here has no promise from this page.

"Newer than" names the last release without the form, and `—` marks a form
that release already had. What `fmt` prints
unchanged, such as a `for i in 0..n` header or `map_len(m)`, is canonical
itself. A tuple also makes `fmt` declare its record once in the module
([Tuples](TUPLES-V1.md#the-record)).

`fmt` keeps two things short, because the parser reads them as the very
program whose text spells them out: `println(text)` and `eprintln(text)`
stay calls, and a [provided function](TEXT-TOOLKIT-V1.md#split-and-lines) such
as `string_split` stays out of the file. The rows below show the write that a
`println` means; that is the text of the program, which the graph and a
[semantic patch](SEMANTIC-PATCH-V2.md) hold, and `fmt` prints
`println(…)` in its place. The same holds for a field of `string_format`
such as `{:.2}` or `{:>6}` and for `string_from_f64(x)`: `fmt` keeps the
field, and the text of the program has the block that pads and the call of the
provided function, `f64_fixed_text` or `f64_shortest_text`, that prints an `f64`.

A line of a template is `println("{n} of {}", v.len())` in `fmt` of a single
file: a name or a field of one stands in the braces, and every other value behind
the template. `string_format` outside such a line keeps its values behind it.

`fmt` of a single file also keeps the small forms: `x += 1`, `a + b` for
`string_concat`, `Some(x)`, `None`, `Ok(x)` and `Err(e)`, `v.len()`,
`m.len()`, `m.get_or(k, 0)`, `m.insert(k, x)`, `[1, 2]`, `v[i]`,
`if let P = x { … }`, `let (a, b) = f(x)`, `m[k] = m[k] - 3`,
`env_get_or("NAME", d)`, `string_to_upper(s)` and `string_to_lower(s)`, and a
name or a literal where the text of the program has `string_as_str(name)` or
`str"…"`. It breaks a line of more than 100 characters at its outermost
blocks, one line for each statement and each arm, and again inside where a
line is still too long; what fits stays on one line. Each form is kept only where a parse of the result
prints the text of the program byte for byte, so a `+` of numbers stays. What
`fmt` prints depends on the program alone: two files of one program, and the
text with everything, are printed alike. It still writes `permit` and `@id`.
A `uses` that the parser derives from the `permit` and the calls of a function
is left out: the `permit` names every authority of the file once. A `uses`
that is narrower, one in another order than the derived one, and the `uses`
of a test with a declared input stay written.

`fmt` writes no text that is not read back as the same program. Where the
text with everything of a file is not, `fmt` and `fmt --check` fail and the
file keeps its bytes: with the refusal that `check` has for the source, or
with `SPX-P106` at the function whose text is not read.

It writes `} else if c { … }` for `} else { if c { … } }`, and
`const SIZE: i64 = 5;` with `SIZE` for `fn SIZE() -> i64 { 5 }` with `SIZE()`:
the declarations and every use together, or none of them.

It writes `v[i].f` for `vec_field<T>(v, i, "f")`, `v[i].f += x`,
`if let Some(x) = v.pop() { … }` and `v.pop().unwrap_or(d)` for the `if` that
takes the last element off, `v.len() as i64`, `match f(x)` for `match own f(x)`,
`|x| e` for `fn(x: T) -> U { e }`, and a character among the values of a format
without `string_from_char`.

It writes `(a, b)` for `TupleI64I64 { first: a, second: b }`, and `(i64, i64)`
for `TupleI64I64` without the declaration of that record, where every value
of it is written as a tuple.

It keeps four more forms by the same rule. A method stands for its function
behind a name alone: `text.split(",")`, `lines`, `replace`, `starts_with`,
`ends_with`, `contains`, `chars`, `parts.join("-")`, `reverse`, `index_of`,
`c.is_digit()`, `is_alphabetic`, `is_whitespace`, and `x.exp()`, `ln`, `sqrt`,
`abs`, `floor`, `powf`; `text.trim()`, `text.len()` and the other methods
that the parser reads as another program stay a function call. A `for` over
`a..b + 1` is printed `a..=b` where `b` is one word. An arm of a `match` that
is a statement ends without the `0` that the text of the program gives it.
The `if` that ends a function and holds the rest of it in its `else` is
printed as the early `return` it was: `if c { …; return 2; }` and then the
statements, where the `else` holds more than a value. The `match` that ends
a function and holds the rest of it in the arm that binds a name, while its
other arm returns, is printed as `let n = match … { Some(n) => n, None => {
…; return 2; }, };` and then the statements.

A text that is read is printed without `string_from_str(…)`, and
`parts[1]` stands for `vec_str_at(parts, 1usize)`, `v[1]` for `v[1usize]`,
`v[n - 1]` for `v[usize_from_i64(n - 1)]`, `string_len(word)` for
`str_len_bytes(word)`, `line.contains(p)` for `str_contains(line, p)`,
`n as f64` for `f64_from_i64(n)`, `v.len()` for `i64_from_usize(v.len())`,
`v.sort();` for `v = vec_sort_owned<T>(v);`, and a literal for the generated
name that held it. Each is kept only where the parser puts the long spelling
back, so an owned text, a size that is meant as an `i64` and an index that is
a `usize` by itself stay as they are written.

A `match` whose arms give a variant each is printed as that `match`, for the
generated names that hold its subject and the number of its variant. A
statement `match` whose arms write one name or leave is printed as
`limit = match … { Some(n) => n, None => { …; return 2; }, };`, an arm that
is one write as `None => bad += 1,`, and a statement `match` has no `;`
behind it. A line of more than 100 characters without a block is broken at
the elements of its list, one line each with a `,` behind it.

In the sources of a Project `fmt <dir>` prints the text of the program, the
only one a Project admits.

## In a function body

The rows use `n: i64`, `u: usize`, `x: let mut i64`, `name` and `s: string`,
`t: str`, `v: let mut Vec<i64>`, `names: Vec<string>`,
`m: let mut Map<string, i64>`, `pair: (i64, i64)` and `o: Option<i64>`.
Names that start with `_` are generated.

| Written | `fmt` prints | Newer than | Page |
| --- | --- | --- | --- |
| `let r: Option<i64> = Some(n);` | `let r: Option<i64> = Option<i64>::Some { value: n };` | 0.13.0 | [prelude](PRELUDE-SHORTHAND-V1.md) |
| `let mut r: Option<i64> = None; r = Some(n);` | `let mut r: Option<i64> = Option<i64>::None {}; r = Option<i64>::Some { value: n };` | 0.13.0 | [prelude](PRELUDE-SHORTHAND-V1.md) |
| `let r: Result<i64, string> = Ok(n);` | `let r: Result<i64, string> = Result<i64, string>::Ok { value: n };` | 0.13.0 | [prelude](PRELUDE-SHORTHAND-V1.md) |
| `let r = match o { Some(y) => y, None => 0, };` | `let r = match o { Option::Some { value: y } => y, Option::None {} => 0, };` | 0.13.0 | [prelude](PRELUDE-SHORTHAND-V1.md) |
| `let r: Option<i64> = Option::Some(n);` | `let r: Option<i64> = Option<i64>::Some { value: n };` | 0.13.0 | [prelude](PRELUDE-SHORTHAND-V1.md) |
| `loop { break; }` | `while true { break; }` | 0.13.0 | [pattern](PATTERN-SUGAR-V1.md) |
| `v[0] = v[1];` | `let _if6: i64 = vec_get<i64>(v, 1usize); v = vec_set<i64>(v, 0usize, _if6);` | 0.13.0 | [list](LIST-SYNTAX-V1.md) |
| `if let Some(y) = o { x = y; }` | `let _if6 = match o { Option::Some { value: y } => { x = y; 0 }, _ => { 0 }, };` | 0.13.0 | [prelude](PRELUDE-SHORTHAND-V1.md) |
| `let r = if let Some(y) = o { y } else { 0 };` | `let r = match o { Option::Some { value: y } => { y }, _ => { 0 }, };` | 0.13.0 | [prelude](PRELUDE-SHORTHAND-V1.md) |
| `match o { Some(y) => { x += y; }, None => {}, }` | `match o { Option::Some { value: y } => { x = x + y; 0 }, Option::None {} => { 0 }, };` | 0.13.0 | [pattern](PATTERN-SUGAR-V1.md) |
| `match o { Some(y) => x += y, None => (), }` | `match o { Option::Some { value: y } => { x = x + y; 0 }, Option::None {} => 0, };` | 0.13.0 | [pattern](PATTERN-SUGAR-V1.md) |
| `let r: Option<string> = match o { Some(y) => Some(name), None => None, };` | `let r: Option<string> = { let _if6 = match o { Option::Some { value: y } => 0, Option::None {} => 1, }; if _if6 == 0 { Option<string>::Some { value: match o { Option::Some { value: y } => name, Option::None {} => "", } } } else { Option<string>::None {} } };` | 0.13.0 | [pattern](PATTERN-SUGAR-V1.md) |
| `let r = match n { 1..=5 => 1, _ => 0, };` | `let r = match n { _if6 if _if6 >= 1 && _if6 <= 5 => 1, _ => 0, };` | 0.13.0 | [pattern](PATTERN-SUGAR-V1.md) |
| `let r = 0xff + 0o17 + 0b1010 + 1_000;` | `let r = 255 + 15 + 10 + 1000;` | 0.13.0 | [pattern](PATTERN-SUGAR-V1.md) |
| `let r = "a" + name;` | `let r = string_concat("a", name);` | 0.13.0 | [string plus](STRING-PLUS-V1.md) |
| `s += "!";` | `s = string_concat(s, "!");` | 0.13.0 | [string plus](STRING-PLUS-V1.md) |
| `s += s.to_string();` | `let _if6 = string_from_str(string_as_str(s)); s = string_concat(s, _if6);` | 0.13.0 | [string plus](STRING-PLUS-V1.md) |
| `let r = t + "!";` | `let r = string_concat(string_from_str(t), "!");` | 0.13.0 | [string plus](STRING-PLUS-V1.md) |
| `let r = string_len(t);` | `let r = str_len_bytes(t);` | 0.13.0 | [string plus](STRING-PLUS-V1.md) |
| `let r = (n, true);` | `let r = TupleI64Bool { first: n, second: true };` | 0.13.0 | [tuples](TUPLES-V1.md) |
| `let r = pair.0 + pair.1;` | `let r = pair.first + pair.second;` | 0.13.0 | [tuples](TUPLES-V1.md) |
| `let (a, b) = pair;` | `let _if6 = pair; let a = _if6.first; let b = _if6.second;` | 0.13.0 | [tuples](TUPLES-V1.md) |
| `(x, x) = (n, x);` | `let _if6 = n; let _if7 = x; x = _if6; x = _if7;` | 0.13.0 | [tuples](TUPLES-V1.md) |
| `let r: Vec<i64> = [1, 2];` | `let r: Vec<i64> = vec_of<i64>(1, 2);` | 0.13.0 | [list](LIST-SYNTAX-V1.md) |
| `let r = string_to_i64(t).unwrap_or(0);` | `let r = match string_to_i64(string_from_str(t)) { Option::Some { value: _if6 } => _if6, Option::None {} => 0, };` | 0.13.0 | [prelude](PRELUDE-SHORTHAND-V1.md) |
| `let r = v[0];` | `let r = vec_get<i64>(v, 0usize);` | 0.13.0 | [list](LIST-SYNTAX-V1.md) |
| `v[0] = n;` | `v = vec_set<i64>(v, 0usize, n);` | 0.13.0 | [list](LIST-SYNTAX-V1.md) |
| `let r = names[0];` | `let r = vec_str_at(names, 0usize);` | 0.13.0 | [list](LIST-SYNTAX-V1.md) |
| `let r = n as u8;` | `let r = u8_from_i64(n);` | 0.13.0 | [casts](CASTS-V1.md) |
| `let r = u as i64;` | `let r = i64_from_usize(u);` | 0.13.0 | [casts](CASTS-V1.md) |
| `let r = 'a' as i64;` | `let r = i64_from_char('a');` | 0.13.0 | [casts](CASTS-V1.md) |
| `let r = match name { "a" \| "b" => 1, _ => 0, };` | `let r = if name == "a" \|\| name == "b" { 1 } else { 0 };` | 0.13.0 | [call](CALL-SUGAR-V1.md) |
| `let r = match t { "a" => 1, _ => 0, };` | `let r = if t == str"a" { 1 } else { 0 };` | 0.13.0 | [call](CALL-SUGAR-V1.md) |
| `let r = apply(\|y\| y * 3, n);` | `let r = apply(fn(y: i64) -> i64 { y * 3 }, n);` | 0.13.0 | [call](CALL-SUGAR-V1.md) |
| `for i in 0..n { x = x + i; }` | `for i in 0..n { x = x + i; 0 }` | 0.13.0 | [range for](RANGE-FOR-V1.md) |
| `for i in 0..=n { x = x + i; }` | `for i in 0..n + 1 { x = x + i; 0 }` | 0.13.0 | [range for](RANGE-FOR-V1.md) |
| `for item in names { println(item); }` | `for item in names { { let _if8 = string_concat(string_from_str(item), "\n"); let _if9 = string_as_str(_if8); let _if11 = str_as_bytes(_if9); stdout_append(_if11) }; 0 }` | 0.13.0 | [range for](RANGE-FOR-V1.md) |
| `for ch in name { if ch == 'a' { x = x + 1; } }` | `for ch in name { if ch == 'a' { x = x + 1; } 0 }` | 0.13.0 | [text for](TEXT-FOR-V1.md) |
| `x += n;` | `x = x + n;` | 0.13.0 | [range for](RANGE-FOR-V1.md) |
| `for i in 0..n { x += i; }` | `for i in 0..n { x = x + i; 0 }` | 0.13.0 | [range for](RANGE-FOR-V1.md) |
| `println("hi " + name);` | `{ let _if6 = string_concat(string_concat("hi ", name), "\n"); let _if7 = string_as_str(_if6); stdout_write(str_as_bytes(_if7)) };` | 0.13.0 | [println](PRINTLN-V1.md) |
| `let r = s.contains("b");` | `let r = string_contains(s, "b");` | 0.13.0 | [method](METHOD-CALLS-V1.md) |
| `let r = s.starts_with("a");` | `let r = string_starts_with(s, "a");` | 0.13.0 | [method](METHOD-CALLS-V1.md) |
| `let r = s.is_empty();` | `let r = string_is_empty(s);` | 0.13.0 | [method](METHOD-CALLS-V1.md) |
| `let r = name.as_str();` | `let r = string_as_str(name);` | 0.13.0 | [method](METHOD-CALLS-V1.md) |
| `let r = name.to_string();` | `let r = string_from_str(string_as_str(name));` | 0.13.0 | [method](METHOD-CALLS-V1.md) |
| `let r = "abc".to_string();` | `let r = "abc";` | 0.13.0 | [method](METHOD-CALLS-V1.md) |
| `let r = t.to_string();` | `let r = string_from_str(t);` | 0.13.0 | [method](METHOD-CALLS-V1.md) |
| `let r = v.len();` | `let r = vec_len<i64>(v);` | 0.13.0 | [method](METHOD-CALLS-V1.md) |
| `let r = v.is_empty();` | `let r = vec_len<i64>(v) == 0usize;` | 0.13.0 | [method](METHOD-CALLS-V1.md) |
| `v.push(n);` | `let _if8 = { let _if7 = if vec_len<i64>(v) == vec_capacity<i64>(v) { let _if6 = vec_len<i64>(v); v = vec_reserve_exact<i64>(v, if _if6 < 8388608usize { _if6 + 1usize } else { 16777216usize - _if6 }); 0 } else { 0 }; v = vec_push<i64>(v, n); 0 };` | 0.13.0 | [method](METHOD-CALLS-V1.md) |
| `let r = m["k"];` | `let r = if map_has<string, i64>(m, "k") { map_get_or<string, i64>(m, "k", 0) } else { map_value_at<string, i64>(m, map_len<string, i64>(m)) };` | 0.13.0 | [map](MAP-SYNTAX-V1.md) |
| `m["k"] = n;` | `m = map_set<string, i64>(m, "k", n);` | 0.13.0 | [map](MAP-SYNTAX-V1.md) |
| `for (key, value) in m { x += value; }` | `let mut _if6 = 0usize; let _if7 = map_len<string, i64>(m); while _if6 < _if7 { let key = map_key_at<string, i64>(m, _if6); let value = map_value_at<string, i64>(m, _if6); _if6 = _if6 + 1usize; x = x + value; 0 }` | 0.13.0 | [map](MAP-SYNTAX-V1.md) |
| `for key in m { println(key); }` | `let mut _if6 = 0usize; let _if7 = map_len<string, i64>(m); while _if6 < _if7 { let key = map_key_at<string, i64>(m, _if6); _if6 = _if6 + 1usize; { let _if8 = string_concat(string_from_str(string_as_str(key)), "\n"); let _if9 = string_as_str(_if8); let _if11 = str_as_bytes(_if9); stdout_append(_if11) }; 0 }` | 0.13.0 | [map](MAP-SYNTAX-V1.md) |
| `map_insert(m, "k", n);` | `m = map_set(m, "k", n);` | 0.13.0 | [map](MAP-SYNTAX-V1.md) |
| `map_set(m, "k", n);` | `m = map_set(m, "k", n);` | 0.13.0 | [map](MAP-SYNTAX-V1.md) |
| `map_remove(m, "k");` | `m = map_remove(m, "k");` | 0.13.0 | [map](MAP-SYNTAX-V1.md) |
| `m = map_insert(m, "k", n);` | `m = map_set(m, "k", n);` | 0.13.0 | [map](MAP-SYNTAX-V1.md) |
| `let r = map_contains(m, "k");` | `let r = map_has(m, "k");` | 0.13.0 | [map](MAP-SYNTAX-V1.md) |
| `let r = map_len(m);` | `let r = map_len(m);` | 0.13.0 | [map](MAP-SYNTAX-V1.md) |
| `let r: Map<string, i64> = map_new(4usize);` | `let r: Map<string, i64> = map_new(4usize);` | 0.13.0 | [map](MAP-SYNTAX-V1.md) |
| `let r = n & x;` | `let r = i64_bit_and(n, x);` | 0.13.0 | [bit operators](NUMERIC-FUNCTIONS-V1.md) |
| `let r = n \| x;` | `let r = i64_bit_or(n, x);` | 0.13.0 | [bit operators](NUMERIC-FUNCTIONS-V1.md) |
| `let r = n ^ x;` | `let r = i64_bit_xor(n, x);` | 0.13.0 | [bit operators](NUMERIC-FUNCTIONS-V1.md) |
| `let r = n << 2;` | `let r = i64_shl(n, 2);` | 0.13.0 | [bit operators](NUMERIC-FUNCTIONS-V1.md) |
| `let r = n >> 2;` | `let r = i64_shr(n, 2);` | 0.13.0 | [bit operators](NUMERIC-FUNCTIONS-V1.md) |
| `let r = ~n;` | `let r = i64_bit_not(n);` | 0.13.0 | [bit operators](NUMERIC-FUNCTIONS-V1.md) |
| `x &= n;` | `x = i64_bit_and(x, n);` | 0.13.0 | [bit operators](NUMERIC-FUNCTIONS-V1.md) |
| `x <<= 1;` | `x = i64_shl(x, 1);` | 0.13.0 | [bit operators](NUMERIC-FUNCTIONS-V1.md) |
| `let r: int = u as int;` | `let r: i64 = i64_from_usize(u);` | 0.13.0 | [declaration](DECLARATION-SUGAR-V1.md) |
| `if n > 0 { x = n; }` | `if n > 0 { x = n; }` | — | [statement if](LANGUAGE-ERGONOMICS-V1.md) |
| `let r = t == "base";` | `let r = t == str"base";` | 0.13.0 | [string plus](STRING-PLUS-V1.md) |
| `let r = string_slice(t, 0, 1);` | `let r = string_slice(string_from_str(t), 0, 1);` | 0.13.0 | [string plus](STRING-PLUS-V1.md) |
| `let r: string = t;` | `let r: string = string_from_str(t);` | 0.13.0 | [string plus](STRING-PLUS-V1.md) |
| `let r: string = names[0];` | `let r: string = string_from_str(vec_str_at(names, 0usize));` | 0.13.0 | [string plus](STRING-PLUS-V1.md) |
| `s = t;` | `s = string_from_str(t);` | 0.13.0 | [string plus](STRING-PLUS-V1.md) |
| `let r = string_format("{n} {t}");` | `let r = string_format("{} {}", n, string_from_str(t));` | 0.13.0 | [value in a field](PRINTLN-V1.md) |
| `let r = string_format("{}", t);` | `let r = string_format("{}", string_from_str(t));` | 0.13.0 | [string plus](STRING-PLUS-V1.md) |
| `let r: Vec<string> = [t, "a"];` | `let r: Vec<string> = vec_of<string>(string_from_str(t), "a");` | 0.13.0 | [string plus](STRING-PLUS-V1.md) |
| `let r = string_format("{}", if n > 0 { t } else { "a" });` | `let r = string_format("{}", if n > 0 { string_from_str(t) } else { "a" });` | 0.13.0 | [string plus](STRING-PLUS-V1.md) |
| `let r = string_from_str(name);` | `let r = string_from_str(string_as_str(name));` | 0.13.0 | [string plus](STRING-PLUS-V1.md) |
| `let r = if n > 0 { t } else { "a" };` | `let r: string = if n > 0 { string_from_str(t) } else { "a" };` | 0.13.0 | [string plus](STRING-PLUS-V1.md) |
| `let r = [t, "a"];` | `let r = vec_of<string>(string_from_str(t), "a");` | 0.13.0 | [list](LIST-SYNTAX-V1.md) |
| `let r = v[n];` | `let r = vec_get<i64>(v, usize_from_i64(n));` | 0.13.0 | [list](LIST-SYNTAX-V1.md) |
| `let r = v[n - 1];` | `let r = vec_get<i64>(v, usize_from_i64(n - 1));` | 0.13.0 | [list](LIST-SYNTAX-V1.md) |
| `v[n] = 1;` | `v = vec_set<i64>(v, usize_from_i64(n), 1);` | 0.13.0 | [list](LIST-SYNTAX-V1.md) |
| `let r = u + 1;` | `let r = u + 1usize;` | 0.13.0 | [casts](CASTS-V1.md) |
| `let r = x < v.len();` | `let r = x < i64_from_usize(vec_len<i64>(v));` | 0.13.0 | [casts](CASTS-V1.md) |
| `let r: i64 = v.len();` | `let r: i64 = i64_from_usize(vec_len<i64>(v));` | 0.13.0 | [casts](CASTS-V1.md) |
| `for i in 0..v.len() { x += i; }` | `for i in 0usize..vec_len<i64>(v) { x = x + i64_from_usize(i); 0 }` | 0.13.0 | [casts](CASTS-V1.md) |

## Declarations

| Written | `fmt` prints | Newer than | Page |
| --- | --- | --- | --- |
| `@id("app.limit") const LIMIT: i64 = 60 * 60; @id("app.use") fn used() -> i64 { LIMIT }` | `@id("app.limit") fn LIMIT() -> i64 { 60 * 60 } @id("app.use") fn used() -> i64 { LIMIT() }` | 0.13.0 | [declaration](DECLARATION-SUGAR-V1.md) |
| `@id("app.log") fn log(n: i64) { return; }` | `@id("app.log") fn log(n: i64) -> i64 { 0 }` | 0.13.0 | [declaration](DECLARATION-SUGAR-V1.md) |
| `@id("app.f") pub fn f() -> i64 { 1 }` | `@id("app.f") fn f() -> i64 { 1 }` | 0.13.0 | [call](CALL-SUGAR-V1.md) |
| `@id("app.c") class C { @id("app.c.v") v: i64, @id("app.c.get") fn get(self) -> i64 { self.v } }` | `@id("app.c") class C { @id("app.c.v") v: i64, @id("app.c.get") fn get(self: C) -> i64 { self.v } }` | 0.13.0 | [call](CALL-SUGAR-V1.md) |
| `@id("app.t") fn t(n: i64) -> (i64, bool) { return (n, true); }` | `@id("app.t") fn t(n: i64) -> TupleI64Bool { TupleI64Bool { first: n, second: true } }` | 0.13.0 | [tuples](TUPLES-V1.md) |
| `@id("app.o") fn o(n: i64) -> Result<i64, string> { if n > 0 { Ok(n) } else { Err("low") } }` | `@id("app.o") fn o(n: i64) -> Result<i64, string> { if n > 0 { Result<i64, string>::Ok { value: n } } else { Result<i64, string>::Err { error: "low" } } }` | 0.13.0 | [prelude](PRELUDE-SHORTHAND-V1.md) |
| `@id("app.one") fn test_one() -> i64 { let n = 1; assert(n == 1); assert_eq(n, 1); 0 }` | `@id("app.one") fn test_one() -> i64 { let n = 1; if !(n == 1) { 1 } else { if n != 1 { 2 } else { 0 } } }` | 0.13.0 | [assertions](PROJECT-TEST-CASES-V1.md) |
| `@id("app.first") fn first(v: borrow Vec<i64>) -> i64 { v[0] } @id("app.use") fn used() -> i64 { first([1, 2]) }` | `@id("app.first") fn first(v: borrow Vec<i64>) -> i64 { vec_get<i64>(v, 0usize) } @id("app.use") fn used() -> i64 { { let _if9: Vec<i64> = vec_of<i64>(1, 2); first(_if9) } }` | 0.13.0 | [declaration](DECLARATION-SUGAR-V1.md) |
| `@id("app.up") fn up(n: i64) -> i64 { n += 1; n }` | `@id("app.up") fn up(n: i64) -> i64 { let mut _if6 = n; _if6 = _if6 + 1; _if6 }` | 0.13.0 | [declaration](DECLARATION-SUGAR-V1.md) |

## A whole file

The file is `spelling.spx`.

| Written | `fmt` prints | Newer than | Page |
| --- | --- | --- | --- |
| `module app.x; fn main() -> i64 { 0 }` | `module app.x; @id("app.x.main") fn main() -> i64 { 0 }` | 0.13.0 | [declaration](DECLARATION-SUGAR-V1.md) |
| `fn main() -> i64 { 0 }` | `module spelling; @id("spelling.main") fn main() -> i64 { 0 }` | 0.13.0 | [declaration](DECLARATION-SUGAR-V1.md) |
