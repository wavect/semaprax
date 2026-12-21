# Runtime replay of pinned upstream cases

`replay_runtime.py` reads the exact checked-in sources and selection rules from `schema-suite/suite.py` and `schema-suite/annotations.py`. The suite pins revision `b529d5fbf5e200f4723c3a7f895ca1e8aeb07572`, the SHA-256 manifest, each source file, and the annotation files. The selection includes the Draft 2020-12 compatible groups of both studies. Groups outside those studies' dialect selections are outside this replay.

The runtime lowerer decides admission. Each refused group is reported with its code and path. Admitted groups run against the pinned engine and each result is compared to upstream validity. A fresh channel is used per group, with at most 32 documents per exchange. Counts are by document, with a breakdown by upstream file keyword and a record for every selected group. Engine failures, malformed or limit results, mismatches and failure to refuse a synthetic unknown keyword make the process exit nonzero. The output includes raw result words. The check compares validity and pins the selection of 354 decisions, the 147 matches and the precise set of refused groups. Refused documents count separately.

Run from the repository root with an already built engine, its `sha256:` pin and an existing absolute SSD scratch directory.

```sh
python3 -I -B benchmarks/cross-language-v1/ailang/schema-paired/replay_runtime.py --engine /absolute/path/to/engine --engine-pin sha256:HEX_DIGEST --scratch /absolute/path/to/scratch > /absolute/path/to/replay.json
```

Check the exit status and `success` before using the report. The results apply only to that sample and exclude timing and diagnostic order.
