// Observe the generated helper on a fresh context. Keep the probe as a linked symbol.
#define main spx_application_main
#include "generated.c"
#undef main

__attribute__((noinline)) int64_t thera_probe(int64_t x, int64_t y) {
    struct spx_context ctx = {0};
    struct spx_status_entry records[4];
    if (!spx_context_init(&ctx, 19, records, 4, NULL, NULL, NULL))
        __builtin_trap();
    int64_t out = 0;
#ifdef CLIP
    spx_status_token status = spx_decl_6170702e636c6970(&ctx, x, y, &out);
#else
    spx_status_token status = spx_decl_6170702e6275636b6574(&ctx, x, &out);
#endif
    if (status != SPX_STATUS_SUCCESS || ctx.call_depth != 0)
        __builtin_trap();
    return out;
}

int main(int argc, char **argv) {
    if (argc != 3) return 2;
    printf("%lld\n", (long long)thera_probe(strtoll(argv[1], NULL, 10),
                                          strtoll(argv[2], NULL, 10)));
    return 0;
}
