# Missing match arms in Almide and SEMAPRAX

Status: Comparative review of missing match arms.

Audience: Language designers and compiler contributors.

When a variant gains a case with a payload, a compiler can identify the
missing case without giving the author a pattern the parser accepts.
For example, the SEMAPRAX witness `Choice::Number { .. }` describes a
missing case. The corresponding arm can start with
`Choice::Number { value: arg1 }`. The author still has to choose the result.

[Almide's exhaustiveness check](https://github.com/almide/almide/blob/d528001f55d91d7ae74ace8b42ba411ab0315768/crates/almide-frontend/src/check/exhaustiveness.rs#L390-L454)
reports up to three witnesses and discounts guarded arms.
Its [formatter](https://github.com/almide/almide/blob/d528001f55d91d7ae74ace8b42ba411ab0315768/crates/almide-frontend/src/check/exhaustiveness_fmt.rs#L47-L145)
can supply binders. This comparison uses source inspection of Almide.
The measurements below compare two SEMAPRAX revisions.

## Repair cost

At `2ee9ea9f7` the first SPX-M101 witness stays in the message.
For a variant the caller can name, help lists up to three missing
patterns in declaration order within 512 bytes, counting omitted cases.
Bindings avoid names already in scope and module constants. The
private-provider path still explains how to import the type. Both binaries
printed byte-identical diagnostics for the unimported Decoded variant
in the workspace private layout fixture with its four type imports removed.

Run the [matched trial](../benchmarks/cross-language-v1/almide/missing_patterns.py)
with paths to compilers built at `f61d89a9e` and `2ee9ea9f7`, in that order.
Each step uses `check case.spx --json`. Count all bytes of the source
submitted each time and the complete responses through verification.

| Missing cases | Calls before → after | Source bytes | Response bytes | Combined bytes |
| --- | --- | --- | --- | --- |
| 1 | 2 → 2 | 1,098 → 1,098 | 319 → 365 | 1,417 → 1,463 |
| 2 | 3 → 2 | 1,566 → 1,050 | 515 → 401 | 2,081 → 1,451 |
| 3 | 4 → 2 | 2,004 → 1,020 | 705 → 414 | 2,709 → 1,434 |

The driver repairs only reported cases. It supplies known bodies on both
sides, fills in the original witness using the declaration, and pastes the
new pattern heads verbatim. Each pair ends at byte-identical verified
source. A single missing case costs 46 extra bytes. The savings for two
and three cases depend on resending the full source and on the repair
strategy. A caller that inspects the declaration could already add several
arms in one step. No provider token count or model success rate was measured.
