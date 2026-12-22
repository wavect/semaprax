# Parameterized assertion mutation matrix

Compare up to eight named helper-body candidates against up to eight explicit
argument vectors for one pure persistent assertion root. Supply a JSON array
of unique vectors such as `[["2","false"],["2","true"]]`. Each vector contains
up to four canonical i64 or Boolean strings in parameter order. The review
prepares the graph and contract checks before the first vector and reuses them
across the pool. A candidate may change only the body of the named reachable
helper and must preserve contract dependencies. Invalid candidates appear
separately in the result.

```sh
python3 -I -B scripts/graph_review/mutation_matrix.py \
  --compiler /absolute/compiler --baseline /absolute/base.spx \
  --vectors /absolute/vectors.json --root demo.root --target demo.helper \
  --candidate first=/absolute/first.spx --candidate second=/absolute/second.spx \
  --scratch /absolute/private-scratch > /absolute/full.json
```

The baseline runs first for each vector. A non-returning or unattempted baseline blocks the candidate cells for that vector. Candidate postcondition failures count only after a private checked caller and complete trace attribute a unique failure to the root or reachable callee. Runtime failures, invalid candidates, blocked and unattempted cells are retained and never count as kills. A survivor is not proof of equivalence. Interpreter calls run sequentially; `--max-executions` bounds direct calls at 0–72 (default 72). Each postcondition failure may require one additional trace and one wrapper compilation. A zero budget still performs checked graph admission.

The selected vector indices are an exact minimum-cardinality cover of **observed** postcondition kills, with ties broken by input order. They do not cover unobserved, invalid, blocked or unattempted candidates and do not establish global test adequacy. The full receipt binds source, ordered vectors, compiler, tools, graph digests, results and trace evidence. `--compact` returns a digest and the dispositions and selection. `--verify /absolute/full.json` reruns everything and compares the full LF-terminated receipt, even for compact output. `--max-bytes` refuses an oversized response. Exit 0 means every supplied candidate was observed killed and all planned cells were attempted with returning baselines; 4 means an incomplete or non-killing matrix, and 2 means refusal. The receipt grants no authority to alter source.

Run the focused tests with an existing compiler and external scratch.

```sh
cd scripts/graph_review
SPX=/absolute/compiler TMPDIR=/absolute/private-scratch python3 -B -m unittest test_mutation_matrix
```
