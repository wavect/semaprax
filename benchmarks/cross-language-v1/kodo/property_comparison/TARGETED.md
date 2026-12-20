# Explicit-range property comparison

This experiment first repeats the pinned Kōdo and SEMAPRAX identity-property
comparison. It then asks the SEMAPRAX witness for the same explicit inclusive
`0..1000` input bounds used by the Kōdo property. Seed 42 and 16 cases apply to
each side. Their generators remain different, so equal bounds and budgets do
not mean they visit the same inputs. A counterexample is a sampled observation,
not an exhaustive proof of a range.

The targeted witness report is bound to the exact source, revision, stable ID,
seed, bounds and budgets. The harness independently checks these fields,
requires strict exits, replays the full report byte-for-byte, and refuses a
changed receipt or changed bounds. The broken identity must reduce to 101,
while the valid identity must finish without an observed counterexample.

A separate two-parameter example tests explicit Cartesian product enumeration
and the coupled shrinker on equal arguments. A two-boolean example stops after
three of four combinations and must return the strict inconclusive exit. These
are separate specimens, not additional Kōdo parity claims.

With pinned explicit local executables, run
`python3 -I -B targeted.py --kodoc "$KODOC" --runtime "$KODO_RUNTIME" --z3-library "$Z3" --witness "$WITNESS"`.
The script creates a temporary work directory, compiles Kōdo tests, executes
both witness modes and emits a deterministic JSON summary with source and tool
hashes. It does not publish artifacts. Test parser controls with
`python3 -I -B -m unittest discover -s . -p test_targeted.py`.
