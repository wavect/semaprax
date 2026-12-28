# Type Detail v1

Status: authored implementation; focused qualification is pending. A first repair
measurement with a very small model shows no gain.
Audience: SEMAPRAX authors, coding agents and compiler contributors.

Two changes help the next edit after a failed `check`. Every name suggestion
carries the signature of the name it suggests. And an opt-in mode of `check`
writes, under each type mismatch, every step that set the type the position
expects.

## Name suggestions

A suggestion keeps its first line and gains one indented line, in the line
grammar of a [hole report](TYPED-HOLES-V1.md):

```text
error[SPX-T203]: unknown function `total` at names.spx:29:13
  help: did you mean `total_of`?
    function total_of(left: i64, right: i64) -> i64
```

| Suggestion | Line under it |
| --- | --- |
| a declared or imported function | `function <name>(<parameters>) -> <result>`, with the type parameters after the name |
| a compiler-owned function of the hole report's fixed list | `built-in <signature>` |
| a function of a bundled library, one edit away | `library <declaration head>` |
| a method of the receiver's class or of a class it extends | `method <signature>` |
| a field of the record, class or variant case | `field <name>: <type>` |
| another module's function in a Project | `function <signature>` |
| a binding, for an unknown value | `binding <name>: <type> (<mode>)` |
| a variant case | `case <Type>::<Case> { <field>: <type>, … }` |

A compiler-owned function outside the fixed list, such as a collection
operation, is suggested by name alone.

An unknown value (`SPX-T202`) of at least 3 bytes is answered with the one
nearest name that the syntax binds before it: a parameter, or a `let` of a
block around the read. Names are ranked as function names are. The `binding`
line is present when the parameter or `let` declares its type or the `let`
holds a literal or a call of a declared function. Bindings of a `for`, a
`match` arm or a closure are not candidates. These two lines are added after
the verifier, from its rows and the program, so every copy of the verifier
yields them alike.

The language server shows the help under the message of its diagnostic, and
the MCP tools `check_source`, `run_source` and `check_project` print it, so
both carry the same lines.

### Ranking of function names

For an unknown function the candidates are the functions the module declares
or imports and the compiler-owned functions.

1. A prefix match ranks first: the written name starts the candidate or the
   candidate starts the written name, the shorter of the two has at least 3
   bytes and at least half the bytes of the longer. Among prefix matches the
   one that differs by fewer bytes is better.
2. Then come candidates within `1 + length / 5` edits of the written name, the
   nearer the better.

A suggestion is made only when one candidate is best. In the example `total`
starts `total_of`, which therefore outranks `totem`, two edits away.
A direct call without type arguments can break a spelling tie when exactly
one of the equally best functions takes the supplied number of arguments.
For example, given `height()` and `weight(k: i64)`, `deight()` suggests
`height` and `deight(2)` suggests `weight`. No lower rank participates.

This tie rule is limited to modules checked directly without imports or
interfaces. Every tied name must denote an unshadowed local, ordinary, pure,
nongeneric declaration. The entry point, compiler operations, projected
signatures and uncertain bindings cannot break ties. Argument count alone
establishes neither argument types nor intent. The editor still checks the
entire proposed repair against the exact buffer before offering a checked edit.

[Method and field suggestions](MEMBER-HINTS.md) use bounded edit distance
with adjacent swaps. A unique match on argument count after `self` can
break a method tie. Field ties stay unresolved.

### Projects

For an unknown call, an exact catalog name takes precedence over stripping a
`str_` or `string_` prefix. A unique text helper can be imported under the
spelling already in the call. For example, `str_to_ascii_upper(line)` needs
`use function @id("std.text.ops.to_ascii_upper") from std.text.ops as str_to_ascii_upper;`.
Multiple owners or a known conflict with the proposed alias or identity leave
the choice to the caller. The hint does not change the manifest or source.

When no function near the written name is in the importing module or the
compiler, and no bundled library function has the name or is one edit from it,
`check` of a Project ranks the functions that the other listed modules declare
under an explicit `@id` by the same rule:

```text
error[SPX-T203]: unknown function `addd` at src/app.spx:6:5
  help: did you mean `add` in module `demo.core`? Import it directly after the `module` line: `use function @id("demo.add") from demo.core as add;`
    function add(left: i64, right: i64) -> i64
```

The exact name of another module's function was already answered with its
import; that help now ends with the same `function` line.

### Readers of the help text

The first line of a suggestion is unchanged, so a reader takes the name from
the first line. The checked edits of `check --json`, `fix` and `editor-buffer`
do so.

## The detailed mode

```text
semaprax check <file|project> --type-detail [--json]
```

The mode runs the ordinary check of the file or Project and changes one thing: the help
of each type mismatch. Codes, messages, positions, the order of the rows, the
exit status and the result line of an accepted file are those of
`check`. A JSON row carries the text in `help` and no checked `fix` member.
With any other argument it prints
`check requires <file|project> --type-detail [--json]` and exits 2.

In a Project the steps and the fitting functions include the functions that the
module imports, under their alias. A parameter of one is named with the `@id` of
its function in place of a position:
``parameter `right: i64` of `@id("demo.add")`: expects `i64` ``.

The same lines are available on request in two other places:

- The MCP tools `check_source` and `check_project` take `"type_detail": true`.
- The language server takes the initialization option
  `{"semaprax": {"typeDetail": true}}` and shows the lines in its diagnostics.

```text
error[SPX-T211]: `if` branches return different types: i64 and bool at detail.spx:19:5
  help: expectation chain:
    1. value of the block at 18:30
    2. the value of `branch`, declared `-> i64` at 18:4
expected type: i64
    function branch(flag: bool) -> i64
    function pick(flag: bool, count: i64) -> i64
    built-in i64_from_i32(value: i32) -> i64
    built-in i64_from_u8(value: u8) -> i64
    built-in i64_from_usize(value: usize) -> i64
    built-in str_len_bytes(s: borrow str) -> i64
    built-in string_byte_at(s: string, index: i64) -> i64
    built-in string_compare(a: string, b: string) -> i64
    omitted: 0 bindings, 3 functions
```

- `expectation chain:` is followed by the numbered steps from the reported
  expression outwards. A step that passes the question on names the enclosing
  expression. The last step names the declaration that decides: a `let` with a
  declared type, a parameter with the position of its declaration, a function
  result, an assigned binding, a record field, or the `bool` of a condition. It
  ends in ``: expects `T` ``. A last step that ends in `: decides no type` means
  the position sets none.
- `value: the last expression of the block, at L:C` follows when the reported
  expression is a block, and points at the expression whose type the block has.
- `expected type:` and the lines under it are a hole report for that type:
  bindings in scope, then functions and built-ins that return it, with the
  limits and the `omitted` line of [Typed Holes v1](TYPED-HOLES-V1.md).

The mode explains these codes, whose position is the expression of the wrong
type: `SPX-T103` (a `return` operand or the value of a function), `SPX-T205`
(an argument), `SPX-T210` (a condition), `SPX-T211` (an `if` with unlike
branches) and `SPX-T232` (the value of a declared binding). A help the row
already has stays first.

### Limits

- The steps are read from the syntax, with the rules of the table in
  [Typed Holes v1](TYPED-HOLES-V1.md#where-the-type-is-known). The verifier
  checks bottom-up, so most mismatches are reported at the position that a
  declaration decides directly and have one step.
- The bindings listed are the parameters and the `let` bindings with a
  declared type that precede the expression in an enclosing block. A `let`
  without a declared type is not listed, and moved bindings are not removed.
- In a Project the sources are read again after the failed check, so a file that
  changed in between is explained as it is then. A callee from a package that is
  not part of the compiler has no signature here, and its argument ends in
  `: decides no type`.

### Why it is opt-in

A preliminary study (arXiv 2606.01522) reports that a small model repaired
more type errors when the message held the full chain of steps than with a
conventional or a minimal message. That result has not been reproduced on
SEMAPRAX programs. The mode stays opt-in, and no default output changes, until
a measurement on SEMAPRAX repair tasks shows a clear gain.

What the text covers was counted without a model, on 2026-12-25 with the build
`53bc147c1`: in 34 example files one literal at a time was replaced by one of
another type, which gave 185 rejected programs.

- 90 programs got a chain. The other 95 failed with a code the mode does not
  explain, most often `SPX-T208`, `SPX-T207` and `SPX-T215`.
- Of 92 chains 80 end in a type. For all 48 `SPX-T211` rows the ordinary
  message does not say which type the position expects; the chain does for 42.
- For the 44 other rows the ordinary message already holds the expected type.
- A chain adds 575 bytes in the median, to a message of 50.

So the added information is mostly in `SPX-T211`.

The 90 programs with a chain were then given to one local model,
`qwen2.5:0.5b`, at temperature 0 with one attempt, once with the ordinary output
of `check` and once with the detailed one. It had to answer with one corrected
line.

| | Ordinary | Detailed |
| --- | --- | --- |
| The model finds the line: passes `check` | 0 of 90 | 0 of 90 |
| The prompt names the line: passes `check` | 3 of 90 | 2 of 90 |
| Equal to the original, in either form | 0 | 0 |

The 95% interval for 0 of 90 is 0 to 4%, for 3 of 90 it is 1 to 9%. A model of
this size is a weak judge: it repairs almost nothing with either text, so the
result shows no gain and does not exclude one for a larger model.

Gate: `cargo test -p semaprax --test cli_check_routing_v1 -- type_detail name_suggestion`.
