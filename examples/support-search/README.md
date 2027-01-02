# Search a support desk offline

The [SEMAPRAX kernel](src/rank.spx) ranks up to 64 passages in one pass
with constant auxiliary space. A local Node host fits a small lexical
model, holds one private index and sends only bounded numeric inputs to
the generated Wasm. No model service, credential or shared store is used.

## Run

From the repository root, set `SPX` to the compiler and `WORK` to an empty
absolute directory. Use Node 22 or later. The source entry point checks a
three-row example with a tie. The query below searches the supplied
synthetic desk and prints two passages with their scores and a replay
receipt. The last argument limits the number of rows scanned.

```sh
p=examples/support-search
"$SPX" run "$p"
"$SPX" test "$p"
"$SPX" build "$p" --target web -o "$WORK/web"
node "$p/search.mjs" "$WORK/web" "$p/desk.json" "invoice billing" 2 64
node "$p/verify.mjs" "$WORK/web" > "$WORK/results.json"
```

The compiler output is trusted executable code. Supply a local UTF-8 JSON
file of at most 256 KiB with 1–64 unique `{id,text}` entries. The CLI
chooses the [local TF-IDF provider](model.mjs) explicitly. It splits
lowercased text into words and numbers, hashes them into 32 buckets and
learns smoothed inverse document frequencies from this corpus. Its revision
includes the algorithm version and a digest of those weights. Collisions
can produce irrelevant hits. This lexical model does not learn synonyms.
The caller can supply vectors from a different model using the same API.

## Use precomputed vectors

```js
import { SearchIndex } from "./index.mjs";
import { load } from "./search.mjs";

const runtime = await load(process.argv[2]);
const scope = { namespace: "billing", revision: "example-v1" };
const index = new SearchIndex(runtime, scope.namespace, scope.revision);
const vector = Array.from({ length: 32 }, (_, i) => Number(i === 0));
index.upsert({ ...scope, id: "invoice", text: "Download the receipt.", vector });
const request = { ...scope, text: "receipt", vector, k: 1, scan: 32 };
const receipt = index.receipt(request);
console.log(index.replay(request, receipt));
index.remove(scope.namespace, "invoice");
```

Use a new index per authorized namespace and model revision. The holder
of an index has access to that namespace. The constructor accepts a fourth
argument, a trusted synchronous provider with `revision`, `dimension: 32`
and `embed(text)`. Omitting the vector requires that binding. Replacing
an ID updates the document. Deletion frees the slot. Neither updates nor
deletions retrain a provider. To retrain, reindex with the new revision.
The host checks the declared revision and dimension. A caller that lies
about a precomputed vector's provenance cannot be detected.

- IDs and namespaces use 1–64 ASCII letters, digits, underscores or
  hyphens. Each text is limited to 2048 UTF-8 bytes. The index rejects
  overflow, stale revisions, nonfinite components and zero norms.
- Inputs are normalized, scaled by 127 and rounded to signed integers,
  then biased by 128 for transport. The checked source rejects byte zero
  and zero vectors. It returns the three best one-based row positions
  packed in base 128 with zero for missing entries. Scores are exact
  integer dot products of quantized vectors. A higher score ranks first.
- The host sorts by ASCII ID and scans the first 1–64 rows. Ties prefer
  the earlier ID. The result includes 1–3 hits when available, the scan
  count and whether the scan omitted rows. The full index holds at most
  2048 vector bytes plus document text, keys and runtime overhead.
- Pass an optional `AbortSignal` after the arguments to upsert, search,
  receipt or replay. Cancellation is cooperative at operation boundaries.
  It cannot interrupt synchronous provider code or an in-progress Wasm call.
- Replay recomputes the query, model binding, whole index including
  unscanned rows, and returned hits. Store the original receipt separately.
  Digests detect changes but carry no signing authority. Keep receipts
  private because someone can test guesses about the inputs.

## Local measurement

[Verification](verify.mjs) includes a precomputed fixture and a separate
run of the fitted lexical model on [12 synthetic documents](desk.json).
It compares six queries to an independent exhaustive sort. All 18 ranked
positions matched the quantized reference. Recall at three against the
unquantized cosine reference was 18/18. This checks ranking fidelity,
not human judgments of relevance. One local Node 24.15.0 run took 1.93 ms
total for the six searches after indexing. Peak RSS for the whole Node
verification process, including the fixtures and runtime, was 64,503,808
bytes. No neural or hosted model was evaluated.

With the repository's offline tokenizer dependencies and a populated
`TIKTOKEN_CACHE_DIR`, count exactly the six query-plus-passage prompts.

```sh
python3 -I -B "$p/tokens.py" < "$WORK/results.json"
```

| Encoding | All passages | Best three | Saved |
| --- | ---: | ---: | ---: |
| cl100k_base | 1322 | 341 | 981 |
| o200k_base | 1316 | 338 | 978 |

These counts exclude chat framing, receipts and model outputs.
