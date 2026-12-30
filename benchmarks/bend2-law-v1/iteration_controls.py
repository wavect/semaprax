"""Small-trip and injected-failure controls for a duplicated C iteration (#3620)."""
import hashlib


STEP = b"static __attribute__((unused)) spx_status_token spx_decl_64697370617463682e73746570(struct spx_context *spx_ctx, int64_t spx_param_0, int64_t spx_param_1, bool spx_param_2, int64_t *spx_result_out) {\n"
INJECT = b"""static unsigned control_calls, control_fail;
""" + STEP + b"""    ++control_calls;
    if (control_calls == control_fail) return spx_rt_sub(spx_ctx, INT64_MIN, INT64_C(1), spx_result_out);
"""
HARNESS = b"""
int main(void) {
    const int counts[] = {0, 1, 2, 3, 4, 5, 7, 6, 6, 6};
    const unsigned failures[] = {0, 0, 0, 0, 0, 0, 0, 1, 2, 4};
    for (unsigned rare = 0; rare < 2; ++rare) {
        for (unsigned i = 0; i < sizeof(counts) / sizeof(counts[0]); ++i) {
            struct spx_status_entry entries[1];
            struct spx_context ctx = {0};
            if (!spx_context_init(&ctx, UINT64_C(1), entries, UINT32_C(1), NULL, NULL, NULL)) return 3;
            int64_t value = INT64_C(-987654321);
            control_calls = 0;
            control_fail = failures[i];
            spx_status_token status = spx_decl_64697370617463682e77616c6b(&ctx, counts[i], rare != 0, &value);
            if (control_fail) {
                const struct spx_normalized_status *detail = spx_status_resolve(&ctx, status);
                if (!detail || detail->code != SPX_STATUS_ARITHMETIC_SUB_OVERFLOW ||
                    strcmp(detail->domain_id, "semaprax.arithmetic.v1") != 0) return 4;
            }
            printf("%u %u %u %lld %u %u\\n", rare, i, (unsigned)status,
                   (long long)value, control_calls, (unsigned)ctx.call_depth);
        }
    }
    return 0;
}
"""
COUNTS = (0, 1, 2, 3, 4, 5, 7, 6, 6, 6)
FAILURES = (0, 0, 0, 0, 0, 0, 0, 1, 2, 4)
SENTINEL = -987654321


def identity(path):
    data = path.read_bytes()
    return {"sha256": hashlib.sha256(data).hexdigest(), "size": len(data)}


def oracle(count, rare):
    value = 1
    for n in reversed(range(count)):
        value = n if rare else (31 * value + n) & 0xFFFF_FFFF
    return value


def controls(root, source, transform, clang, flags, run):
    """Compile both loop shapes with the same deterministic injected step failure."""
    transformed = transform(source)
    results, rows = {}, []
    for name, unit in (("original", source), ("duplicated", transformed)):
        if unit.count(STEP) != 1:
            raise ValueError("unexpected step definition")
        path = root / ("control-" + name + ".c")
        binary = root / ("control-" + name)
        path.write_bytes(unit.replace(STEP, INJECT, 1) + HARNESS)
        build = run([clang, *flags, "-DSPX_NO_ENTRY_WRAPPER", path, "-o", binary])
        if build.returncode != 0:
            raise ValueError(f"control compile failed: {build.stderr[:700]!r}")
        execution = run([binary])
        if execution.returncode != 0 or execution.stderr:
            raise ValueError("control execution failed")
        try:
            cases = [tuple(map(int, line.split())) for line in execution.stdout.splitlines()]
        except ValueError as exc:
            raise ValueError("invalid control output") from exc
        if len(cases) != 2 * len(COUNTS) or any(len(row) != 6 for row in cases):
            raise ValueError("invalid control output")
        for offset, (rare, index, status, value, calls, depth) in enumerate(cases):
            expected_rare, expected_index = divmod(offset, len(COUNTS))
            failure = FAILURES[index] if index == expected_index else -1
            if (rare != expected_rare or index != expected_index or depth != 0 or
                calls != (failure if failure else COUNTS[index]) or
                (status == 0) != (failure == 0) or
                value != (SENTINEL if failure else oracle(COUNTS[index], rare))):
                raise ValueError("control disagrees with oracle or failure protocol")
        results[name] = dict(source=identity(path), binary=identity(binary),
                             build_stderr_bytes=len(build.stderr), cases=[list(row) for row in cases])
        rows.append(cases)
    if rows[0] != rows[1]:
        raise ValueError("duplicated loop differs from original control")
    return results
