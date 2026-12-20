# Paired mutation witness and AILANG observation

```sh
python3 -I -B benchmarks/cross-language-v1/ailang/mutation/measure.py \
  --compiler "$SPX" --ailang "$AILANG" --scratch "$SSD_TMP" > "$SSD_TMP/paired-mutation.json"
SPX="$SPX" python3 -I -B -m unittest discover -s scripts/graph_review/paired -p test_witness.py
```

This live bounded demonstration starts with the existing weak baseline and
surviving changed body, reruns the mutation matrix, finds a paired i64
input, reduces it, and actually checks a proposed appended root on both
versions. It separately reruns the strengthened SEMAPRAX assertion suite. The weak `choose(0) == 10` root misses the branch mutation, while the strong
suite's `choose(1) == 20` root observes a contract failure. A checked
semantically equivalent body change is a no-divergence control on the fixed
input lattice. That observation is not a proof of equivalence.

AILANG independently compiles and executes the actual `choose` function for
baseline, changed and equivalent bodies, once with each corresponding weak
and strong assertion. Its programs return 1 for an observed match and 0 for a
mismatch. The receipt records exact source and stream hashes. The changed body
must pass the weak assertion and fail the strong one. Both controls must pass
both. The programs are checked without requesting solver proof. The two
implementations are not proven equivalent, and no broad cross-language
performance or verification claim follows. The proposed root records the
observed baseline result for human review. It has no authority to alter source
or declare that result correct.

The focused live SEMAPRAX tests also execute a rejected precondition and check
that it remains inconclusive. Use an existing SSD
scratch directory and trusted absolute binaries. All transient source,
compiler output and caches stay in scratch. The caller should run the AILANG
binary in its restricted sandbox.

[Local results](local.json) include six AILANG checks and runs. The
SEMAPRAX search reduced 3 to 1, distinguishing 20 from 21. Reversing
the operands of `x == 0` kept the controls behaviorally identical on
the sample. A trial change to `20 + 0` was refused by the SEMAPRAX
matrix as `changed_target_interface` before comparison. Such rejected
candidates cannot count as detections or survivors.
