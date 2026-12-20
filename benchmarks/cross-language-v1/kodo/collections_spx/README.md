# Collection prompt replay

`check.py --compiler /absolute/semaprax --kodo /absolute/kodo-clone` reads the
pinned task prompts from the parent helper's exact Git revision. It executes
actual SEMAPRAX Vec algorithms on the prompt vectors and additional boundary
vectors. The Python oracle checks scalar results and every element of returned
vectors. A separate generated invocation checks each result vector's length.
The report binds task bytes, source fixture bytes and the compiler executable.

Inputs are bounded to 32 items in the harness. `binary_search` assumes sorted
input. The checked source uses the compiler's ordinary Vec bounds and arithmetic
checks. The report does not imply a source-level proof of sortedness or a
matched Kōdo execution. The interpreter is the measured SEMAPRAX lane.

Run `SPX=/absolute/semaprax python3 -I -B -m unittest discover -s .` here.
The extra vectors include duplicate keys, a singleton, negative elements,
empty inputs where admitted and unequal lengths. Binary search uses the
first matching position. Merge assumes both inputs are sorted. Each
fixture has a fixed example for standalone use. The harness replaces only
the main declaration for each observation.

The compiler refuses borrowing the `result` pseudo-variable in this Vec
postcondition with `SPX-O118`. The two sequence algorithms instead pass
their completed vector through `require_length` before returning. Its
precondition checks the named vector against the input length or sum of
lengths. The helper transfers that same vector to the caller. A negative
test perturbs each required length and expects a contract failure.
