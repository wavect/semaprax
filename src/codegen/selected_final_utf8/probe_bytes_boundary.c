struct observer {
    struct spx_context context;
    struct spx_status_entry entries[64];
    size_t attempts;
    bool refuse_final;
};
static void *retain(void *state) { return state; }
static struct spx_context *context(void *state) { return &((struct observer *)state)->context; }
static void settle(void *state) { (void)state; assert(physical_live == 0); }
static void *allocate_selected(void *state, size_t bytes) {
    struct observer *observer = state;
    assert(!probe_refuse_output_bytes);
    ++observer->attempts;
    return observer->refuse_final ? NULL : malloc(bytes);
}
static void release_selected(void *state, void *owner) {
    (void)state;
    free(owner);
}
static void assert_status(struct observer *observer, spx_status_token status, const char *domain, uint32_t code) {
    const struct spx_normalized_status *normalized = spx_status_resolve(&observer->context, status);
    assert(normalized && normalized->code == code && strcmp(normalized->domain_id, domain) == 0);
    assert(normalized->status_class == SPX_STATUS_CLASS_ADAPTER);
}
int main(int argc, char **argv) {
    assert(argc == 2);
    probe_disable_core_dump();
    const bool bound = strcmp(argv[1], "bound") == 0;
    struct observer observer = {0};
    struct spx_final_utf8_lease lease = {0};
    assert(spx_context_init(&observer.context, 724, observer.entries, 64, NULL, NULL, NULL));
    assert(semaprax_final_utf8_lease_init_v1(&lease, &observer, retain, context, settle, allocate_selected, release_selected));
    struct semaprax_final_utf8_report_v1 report = {0};
    spx_status_token status = 99;
    assert(semaprax_final_utf8_prepare_v1(&lease, bound ? 65 : 0, &status, &report) && status == 0);
    const size_t report_owners = physical_live;
    assert(report_owners == 2);
    const size_t calloc_before = probe_calloc_attempts;
    observer.attempts = 0;
    probe_refuse_output_bytes = strcmp(argv[1], "bytes") == 0;
    observer.refuse_final = strcmp(argv[1], "final") == 0;

    struct semaprax_final_utf8_result_v1 result;
    memset(&result, 0xa5, sizeof result);
    struct semaprax_final_utf8_result_v1 sentinel;
    memcpy(&sentinel, &result, sizeof result);
    const uint64_t required = bound ? 65 : 16;
    assert(semaprax_final_utf8_invoke_v1(&lease, report, required - 1, &status, &result));
    assert(status == 0 && result.kind == 2 && result.required == required);
    assert(!observer.attempts && !probe_output_bytes_attempts && physical_live == report_owners);
    assert(probe_calloc_attempts == calloc_before);
    memcpy(&result, &sentinel, sizeof result);
    assert(semaprax_final_utf8_invoke_v1(&lease, report, required, &status, &result));
    assert(!probe_refuse_output_bytes);
    if (bound) {
        assert_status(&observer, status, "semaprax.byte-buffer.v1", 2);
        assert(memcmp(&result, &sentinel, sizeof result) == 0 && physical_live == report_owners);
        assert(!observer.attempts && !probe_output_bytes_attempts);
        assert(probe_calloc_attempts == calloc_before);
    } else {
        assert(probe_output_bytes_attempts == 1 && observer.attempts == 1);
        if (observer.refuse_final) {
            assert_status(&observer, status, "semaprax.allocation.v1", 1);
            assert(memcmp(&result, &sentinel, sizeof result) == 0 && physical_live == report_owners);
        } else {
            static const uint8_t expected[] = {123,34,120,34,58,34,195,169,92,117,48,48,48,48,34,125};
            assert(status == 0 && result.kind == 1 && physical_live == report_owners + 1);
            struct spx_final_utf8_borrow borrow;
            const uint8_t *data = NULL;
            uint64_t length = 0;
            assert(semaprax_final_utf8_borrow_v1(&lease, result.owner, &borrow, &data, &length));
            assert(length == sizeof expected && memcmp(data, expected, length) == 0);
            assert(semaprax_final_utf8_end_borrow_v1(&lease, borrow));
            assert(semaprax_final_utf8_drop_v1(&lease, result.owner));
            assert(physical_live == report_owners);
        }
    }
    assert(semaprax_final_utf8_release_report_v1(&lease, report, &status));
    assert(status == 0 && physical_live == 0);
    assert(semaprax_final_utf8_lease_close_v1(&lease));
    return 0;
}
