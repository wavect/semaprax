# Application budget experiments

Status: retained evidence; the recorded scope and qualification below apply.

Audience: compiler contributors, tool authors, and reviewers.

Both Git patches apply independently to `17d338d309ab9e824e7a4b3e60648712233dacf4`. From that revision, use `git apply --check` with the patch path to check applicability and `git apply` to try the implementation.

[Catalog borrowed AST](catalog-borrowed-ast.patch) includes the selector, its peak accounting and its source-history update. In the installed Catalog project, the completed mode-six attempt went from 87,046,381 to 86,434,382 charged bytes. An otherwise valid variant with one additional type import exposed a regression. The original implementation completed at exactly 88,668,824 bytes. With the selector, the workspace edge proof requested 48 bytes with 1 left and the build failed. This candidate needs a way to reuse the constructor's ownership decision while preserving fallback admission.

[Sort verification](sort-verification.patch) includes the verifier change and its focused regression test. The candidate skips constructing source paths for roots proved free of sorts. It retains the independent HIR check. The installed Catalog sort verifier went from 3,020 to 2,900 charged bytes. ShiftSim went from 2,479 to 2,303 per invocation, while its reported maximum across retries rose by 6 bytes. Both applications produced byte-identical public test results against their respective baselines at 128 MiB. Both still refused at 64 MiB. Historical source-reader verification remains open for this candidate.

## Sort verification follow-up, 2026-12-14

The patch above records the original experiment. After the reader repair in `e6e198190`, the implementation shares a bounded traversal between the source and retained HIR checks. They still use separate child selectors and sort predicates. An exhausted traversal stack always requests full replay. Contract indices are assigned before filtering so a skipped expression cannot renumber a later sort.

A local comparison against `e6e198190` exercised the two installed projects with the same compiler instrumentation on both sides. At 128 MiB the public test envelopes matched byte for byte. The only graph differences were `budget.used_builder_bytes` and the dependent `graph_digest`.

| Installed project | Successful attempt before → after | Maximum across attempts before → after |
| --- | ---: | ---: |
| Catalog | 131,809,522 → 131,809,402 | 131,809,522 → 131,809,402 |
| ShiftSim | 120,898,857 → 120,898,681 | 134,217,719 → 134,217,725 |

ShiftSim's first refused attempt progressed farther in HIR loan planning. It requested 16 bytes with 3 remaining, previously 10 with 9 remaining. The reported maximum therefore increased by 6 bytes. At 64 MiB both applications still returned the original SPX-G171 diagnostic. These measurements do not establish original-budget acceptance.
