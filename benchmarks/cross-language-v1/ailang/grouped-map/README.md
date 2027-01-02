# Grouped counts in a nested map

On 1 January 2027 the AILANG v1.10.0 executable (commit `819838b`, SHA-256
`ddc2837c53bb51325b81c0e50191119b86c886bcbf22ca44e13c98ac6721bb10`)
and SEMAPRAX 0.15.0 development build produced the same three lines.
The [SEMAPRAX test](../../../../tests/language/printing_web/nested_maps.rs)
ran locally on the interpreter, native C and Node Wasm. AILANG ran with
`run --caps IO --entry main grouped.ail` in a temporary directory, with
the temporary module path warning. No timings were collected.

[grouped.spx](grouped.spx) and [grouped.ail](grouped.ail) count the same 4,096
generated events in a map of maps, replace one count, visit every entry and read
a missing key. Both printed

```text
16 976
5092 33708
-1
```

The lines hold the groups and entries, the sum of all counts and the sum weighted
by group number, and the fallback for the missing key. The expected values were
worked out by hand from the input: 976 distinct pairs, and the replaced pair
`g3`/`w5` occurs 4 times, so `4096 - 4 + 1000` and `30720 - 12 + 3000`.

The sums do not depend on the order in which AILANG lists the values. SEMAPRAX
visits groups and words in ascending order of their UTF-8 bytes. Its map is
changed in place, while the AILANG program builds a new map for each event, so a
timing compares the two idioms and not only the two map implementations.
