// Expose a private probe symbol for one generated status-returning function.
#define main spx_application_main
#include "generated.c"
#undef main

__attribute__((noinline)) spx_status_token remainder_call(
        struct spx_context *ctx, int64_t a, int64_t b, int64_t *out) {
    return spx_decl_6c69622e72656d61696e646572(ctx, a, b, out);
}

int main(int argc, char **argv) {
    struct spx_context context = {0};
    struct spx_status_entry records[4];
    if (argc != 4 || !spx_context_init(&context, 19, records, 4, NULL, NULL, NULL))
        return 2;
    uint32_t depth = (uint32_t)strtoul(argv[3], NULL, 10);
    context.call_depth = depth;
    int64_t out = INT64_C(123456789123456789);
    spx_status_token token = remainder_call(
        &context, strtoll(argv[1], NULL, 10), strtoll(argv[2], NULL, 10), &out);
    if (context.call_depth != depth) return 3;
    if (token == SPX_STATUS_SUCCESS) {
        printf("ok|%lld\n", (long long)out);
        return 0;
    }
    const struct spx_normalized_status *s = spx_status_resolve(&context, token);
    if (!s || out != INT64_C(123456789123456789)) return 4;
    printf("%s|%u\n", s->domain_id, (unsigned)s->code);
    return 0;
}
