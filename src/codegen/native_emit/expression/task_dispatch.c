/* A thunk invokes one normal checked function, with a private result slot.
   The parent is the only publisher of a failure token. */
typedef spx_status_token (*spx_task_call)(struct spx_context *, uint32_t, void *);

#ifdef SPX_TASK_QUEUE
struct spx_task_invocation {
    spx_task_call call;
    void *frame;
    uint64_t nonce;
    uint32_t depth;
    struct spx_status_entry entries[32];
};

static bool spx_task_execute(void *data, uint32_t index) {
    struct spx_task_invocation *invocation = data;
    struct spx_context child = {0};
    if (!spx_context_init(&child, invocation->nonce, &invocation->entries[index],
                          1, NULL, NULL, NULL))
        spx_runtime_invariant_failure("task worker initialization");
    child.call_depth = invocation->depth;
    spx_status_token status = invocation->call(&child, index, invocation->frame);
    if (status != SPX_STATUS_SUCCESS && (status != 1 || child.status_arena.length != 1))
        spx_runtime_invariant_failure("task worker status");
    return status == SPX_STATUS_SUCCESS;
}

/* Keep the fixed-size arenas off the serial path and the recursive caller's frame. */
static __attribute__((noinline)) spx_status_token spx_task_parallel(
    struct spx_context *ctx, uint32_t count, const uint32_t *dependencies,
    spx_task_call call, void *frame, uint32_t *failed
) {
    struct spx_task_invocation invocation;
    invocation.call = call;
    invocation.frame = frame;
    invocation.nonce = ctx->invocation_nonce;
    invocation.depth = ctx->call_depth;
    spx_task_run(count, dependencies, spx_task_execute, &invocation, failed);
    if (*failed == count) return SPX_STATUS_SUCCESS;
    struct spx_status_entry *entry = &invocation.entries[*failed];
    spx_status_token status;
    if (!spx_status_arena_push(ctx, entry->status, &status) ||
        (entry->detail_attached && !spx_status_attach_detail(ctx, status, entry->detail)))
        spx_runtime_invariant_failure("task failure publication");
    return status;
}
#endif

static spx_status_token spx_task_serial(
    struct spx_context *ctx, uint32_t count,
    spx_task_call call, void *frame, uint32_t *failed
) {
    for (*failed = 0; *failed < count; ++*failed) {
        spx_status_token status = call(ctx, *failed, frame);
        if (status != SPX_STATUS_SUCCESS) return status;
    }
    return SPX_STATUS_SUCCESS;
}

static __attribute__((unused)) spx_status_token spx_task_dispatch(
    struct spx_context *ctx, uint32_t count, const uint32_t *dependencies,
    spx_task_call call, void *frame, uint32_t *failed
) {
#ifdef SPX_TASK_QUEUE
    if (ctx->trace == NULL && sizeof(struct spx_context) <= 16384)
        return spx_task_parallel(ctx, count, dependencies, call, frame, failed);
#endif
    (void)dependencies;
    return spx_task_serial(ctx, count, call, frame, failed);
}
