# Parametric template proofs

`prove_templates.py --compiler ABSOLUTE --source FILE --scratch ABSOLUTE` checks
v14 and v34 graph templates independently of whether a concrete instance exists.
It supports pure value parameters of owner-bound type parameters or bool, bool
and equality expressions, immutable local bindings and conditionals. It checks
up to four type parameters, four value parameters, at least one postcondition, eight clauses per phase and
512 expression visits per abstract valuation. Other operations and types are
reported incomplete. Empty precondition domains are incomplete.

For each type parameter the tool enumerates canonical equality partitions of
its input values; bool inputs range over both values. Each abstract domain is
nonempty. Equality and control flow cannot distinguish values within the same
partition, so the finite enumeration covers the admitted fragment for arbitrary
nonempty equality types. Countermodels list type identifiers and partition labels
(or bool values); these are abstract models, not concrete interpreter failures.
They do not assert that a particular concrete type has enough distinct values.

The full receipt pins source, graph, compiler and review tools. `--compact`
provides a digest of the full receipt. `--verify FILE` accepts only an identical
full receipt regenerated from current inputs; compact receipts are not accepted.
The exit codes are 0 for proved, 3 for refuted, 4 for incomplete, and 2 for a
refusal. A module with no templates has an incomplete result. This proof carries no
runtime authority and does not establish concrete execution or resource bounds.
