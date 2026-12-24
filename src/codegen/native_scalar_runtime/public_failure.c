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
    const char *reason = "";
    if (strcmp(status->domain_id, "semaprax.convert.v1") == 0) {
        if (status->code == UINT32_C(1)) reason = " (conversion out of range)";
        else if (status->code == UINT32_C(2)) reason = " (conversion of NaN)";
    } else if (strcmp(status->domain_id, "semaprax.vec.v1") == 0) {
        if (status->code == UINT32_C(1)) reason = " (vec_push beyond capacity: the vector is full; `vec_reserve_exact` or a larger `vec_with_capacity` makes room, and `v.push(x)` on a `let mut v` makes it itself up to 16777216 scalars or 1048576 texts)";
        else if (status->code == UINT32_C(2)) reason = " (vector index out of bounds)";
        else if (status->code == UINT32_C(3)) reason = " (vector allocation failure: no memory, or a capacity over the limit of 16777216 scalars, 1048576 texts or 8192 byte strings or rows)";
    } else if (strcmp(status->domain_id, "semaprax.map.v1") == 0 ||
        strcmp(status->domain_id, "semaprax.map.v2") == 0) {
        if (status->code == UINT32_C(1)) reason = " (a new key in a map or set that is full; create it with a larger capacity)";
        else if (status->code == UINT32_C(3)) reason = " (a map or set holds at most 65536 entries)";
    } else if (strcmp(status->domain_id, "semaprax.runtime.v1") == 0) {
        if (status->code == UINT32_C(2)) reason = " (a List holds at most 8192 items)";
        else if (status->code == UINT32_C(3)) reason = " (a joined text holds at most 16777216 bytes)";
    }
    fprintf(
        stderr,
        "SEMAPRAX operation failure: %s/%u%s\n",
        status->domain_id,
        status->code,
        reason
    );
    return 73;
}
