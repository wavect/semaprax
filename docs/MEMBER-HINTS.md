# Member spelling hints

Status: Diagnostic guide.

Audience: SEMAPRAX developers and editor integrators.

A rejected member name can carry a short correction in `help`. The existing
diagnostic code, message, location and rejection still apply. The verifier
uses the receiver or pattern shape it already resolved.

| Failed lookup | Diagnostic | Candidate source |
| --- | --- | --- |
| `child.distanec()` | `SPX-T203` | Methods of the receiver and its ancestors. Overrides count once. |
| `point.widht` | `SPX-T214` | The fields available to the projection, including inherited class fields. |
| `point.widht = 4` | `SPX-U108` | The fields available to the assignment. Mutability checks still apply. |
| `Shape::Box { widht: 1 }` | `SPX-T212` | Omitted fields of that case. Record construction and updates use the same rule. |
| `Shape::Box { widht: w }` | `SPX-M104` | Omitted fields of that case pattern. A nested record pattern uses the current record's fields. |

For a `Box` with a `width` field, the last example can yield
``did you mean the field `width`?``. The binder `w` is separate. A second
`width` anywhere in that same payload rules it out as a suggestion. The hint
changes no bindings, does no rewriting, and leaves exhaustiveness checks intact.

To contain work on invalid input, the search considers misspellings of 3–64
bytes and candidates up to 64 bytes. It accepts a unique nearest name at
Levenshtein distance one, or up to two for names at least five bytes long.
A single adjacent transposition counts as one typo. For example, `widht`
selects `width` ahead of `weight`.

Field ties produce no suggestion. For a method tie, the verifier suggests a
name only if exactly one nearest method takes the supplied number of arguments
after `self`. With `height()` and `weight(k)`, `deight()` suggests `height` and
`deight(2)` suggests `weight`. An override supplies the signature used for
that name. A unique nearest spelling keeps its suggestion regardless of
argument count. The hint does not check the types of the arguments.

Each declared or written field list is limited
to 128 entries for hints. Method lookup counts each class and declaration
against a shared limit of 128 and suppresses advice on incomplete chains.

[Verifier examples](../tests/language/verifier_hints.rs) cover corrected
programs with canonical round trips and graph export, plus deliberately
ambiguous and out-of-scope spellings.
