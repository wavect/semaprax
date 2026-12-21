/* Private wrapper around the untouched production C; source ID is app.select. */
#define main spx_application_main
#include "generated.c"
#undef main

__attribute__((noinline)) int64_t select_probe(int64_t x, int64_t y) {
    struct spx_context ctx = {0};
    struct spx_status_entry records[4];
    if (!spx_context_init(&ctx, 19, records, 4, NULL, NULL, NULL))
        __builtin_trap();
    int64_t out = 0;
    spx_status_token status = spx_decl_6170702e73656c656374(&ctx, x, y, &out);
    if (status != SPX_STATUS_SUCCESS || ctx.call_depth != 0)
        __builtin_trap();
    return out;
}

int main(int argc, char **argv) {
    if (argc != 3) return 2;
    printf("%lld\n", (long long)select_probe(strtoll(argv[1], NULL, 10), strtoll(argv[2], NULL, 10)));
    return 0;
}
