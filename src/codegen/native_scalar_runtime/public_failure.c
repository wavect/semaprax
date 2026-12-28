/* One plain sentence for a failed operation, ahead of its status line. The
   same text as `status_meaning` of the command line
   (`src/cli_driver/source_execution.rs`), which prints it for the
   interpreter; generated code has no place to add. */
static __attribute__((unused)) const char *spx_failure_meaning(
    const char *domain,
    uint32_t code
) {
    static const struct {
        const char *domain;
        uint32_t code;
        const char *meaning;
    } rows[] = {
        {"semaprax.vec.v1", UINT32_C(1), "vec_push beyond capacity: the vector is full; `vec_reserve_exact` or a larger `vec_with_capacity` makes room, and `v.push(x)` on a `let mut v` makes it itself up to 16777216 scalars or 1048576 texts"},
        {"semaprax.vec.v1", UINT32_C(2), "vector index out of bounds"},
        {"semaprax.vec.v1", UINT32_C(3), "vector allocation failure: no memory, or a capacity over the limit of 16777216 scalars, 1048576 texts or 8192 byte strings or rows"},
        {"semaprax.map.v1", UINT32_C(1), "a new key in a map or set that is full; create it with a larger capacity"},
        {"semaprax.map.v1", UINT32_C(2), "the map has no such key, or an entry number is out of range; `contains_key` asks first, and `get_or` gives a value instead"},
        {"semaprax.map.v2", UINT32_C(2), "the map has no such key, or an entry number is out of range; `contains_key` asks first, and `get_or` gives a value instead"},
        {"semaprax.map.v1", UINT32_C(3), "a `Map<string, i64>` holds at most 1048576 entries"},
        {"semaprax.map.v2", UINT32_C(1), "a new key in a map or set that is full; create it with a larger capacity"},
        {"semaprax.map.v2", UINT32_C(3), "a set, or a map other than `Map<string, i64>`, holds at most 65536 entries"},
        {"semaprax.box.v1", UINT32_C(1), "box allocation failure"},
        {"semaprax.allocation.v1", UINT32_C(1), "the host has no memory for a value"},
        {"semaprax.runtime.v1", UINT32_C(2), "a List holds at most 8192 items"},
        {"semaprax.runtime.v1", UINT32_C(3), "a joined text holds at most 16777216 bytes"},
        {"semaprax.runtime.v1", UINT32_C(4), "a program makes at most 1048576 nodes of recursive variants"},
        {"semaprax.text.v1", UINT32_C(1), "text offset or index out of range"},
        {"semaprax.text.v1", UINT32_C(2), "text slice bound splits a UTF-8 character"},
        {"semaprax.text.v1", UINT32_C(3), "file text is not valid UTF-8"},
        {"semaprax.convert.v1", UINT32_C(1), "conversion out of range"},
        {"semaprax.convert.v1", UINT32_C(2), "conversion of NaN"},
        {"semaprax.command-output.v1", UINT32_C(1), "one run may write at most 65536 bytes to stdout and stderr together"},
        {"semaprax.string-format.v1", UINT32_C(1), "checked literal formatting failed"},
        {"semaprax.filesystem.v1", UINT32_C(1), "invalid relative file path"},
        {"semaprax.filesystem.v1", UINT32_C(2), "file not found"},
        {"semaprax.filesystem.v1", UINT32_C(4), "file too large or too many file operations; file_read_text takes 1048576 bytes a file, one run 64 operations"},
        {"semaprax.filesystem.v1", UINT32_C(5), "file I/O failure"},
        {"semaprax.filesystem.v1", UINT32_C(6), "file access denied"},
        {"semaprax.filesystem.v1", UINT32_C(7), "not a regular file"},
    };
    for (size_t at = 0; at < sizeof rows / sizeof rows[0]; at += 1) {
        if (rows[at].code == code && strcmp(rows[at].domain, domain) == 0) {
            return rows[at].meaning;
        }
    }
    return NULL;
}

static __attribute__((unused)) int spx_public_failure(
    const struct spx_context *spx_ctx,
    spx_status_token token
) {
    const struct spx_normalized_status *status = spx_status_resolve(spx_ctx, token);
    if (status == NULL) {
        fputs("SEMAPRAX native runtime invariant failure: invalid status token\n", stderr);
        return 72;
    }
    const struct spx_status_detail *detail = spx_status_resolve_detail(spx_ctx, token);
    if (status->status_class == SPX_STATUS_CLASS_CONTRACT) {
        if (detail == NULL || detail->failure_kind == NULL ||
            detail->failure_function == NULL || detail->failure_expression == NULL) {
            fputs("SEMAPRAX native runtime invariant failure: missing contract detail\n", stderr);
            return 72;
        }
        fprintf(
            stderr,
            "SEMAPRAX contract failure\n  contract: %s %s in %s\n  arguments: %s\n",
            detail->failure_kind,
            detail->failure_expression,
            detail->failure_function,
            detail->failure_arguments
        );
        return 70;
    }
    if (status->status_class == SPX_STATUS_CLASS_ARITHMETIC) {
        if (detail == NULL || detail->failure_operation == NULL) {
            fputs("SEMAPRAX native runtime invariant failure: missing arithmetic detail\n", stderr);
            return 72;
        }
        fprintf(
            stderr,
            "SEMAPRAX checked arithmetic failure: %s\n",
            detail->failure_operation
        );
        return 71;
    }
    if (strcmp(status->domain_id, "semaprax.runtime.v1") == 0 &&
        status->code == UINT32_C(1)) {
        fprintf(
            stderr,
            "SEMAPRAX runtime failure: call depth exceeded (%u frames)\n"
            "  help: a direct self call in tail position has no frame limit in a scalar function without effects or `ensures`; otherwise use a `while` loop; a function with many hundred local values counts as several frames\n",
            (unsigned int)SPX_MAX_CALL_DEPTH
        );
        return 73;
    }
    const char *conversion_help = "";
    if (strcmp(status->domain_id, "semaprax.convert.v1") == 0) {
        if (status->code == UINT32_C(1)) conversion_help = " (conversion out of range)";
        else if (status->code == UINT32_C(2)) conversion_help = " (conversion of NaN)";
    }
    const char *meaning = spx_failure_meaning(status->domain_id, status->code);
    if (meaning != NULL) {
        fprintf(stderr, "error: %s\n", meaning);
    }
    fprintf(
        stderr,
        "SEMAPRAX operation failure: %s/%u%s\n",
        status->domain_id,
        status->code,
        conversion_help
    );
    return 73;
}
