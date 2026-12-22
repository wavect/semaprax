// Append to the compiler's generated C in a private build directory.
#include <stdio.h>
typedef spx_status_token (*probe)(struct spx_context *, int64_t *);

static void observe(const char *id, probe run) {
    struct spx_status_entry records[4];
    struct spx_context context = {0};
    if (!spx_context_init(&context, 19, records, 4, NULL, NULL, NULL)) {
        puts("context failure");
        return;
    }
    int64_t value = INT64_C(123456789123456789);
    spx_status_token token = run(&context, &value);
    if (token == SPX_STATUS_SUCCESS) {
        printf("%s|ok|%lld\n", id, (long long)value);
        return;
    }
    const struct spx_normalized_status *status = spx_status_resolve(&context, token);
    if (!status || value != INT64_C(123456789123456789)) {
        puts("failure status unresolved or output modified");
        return;
    }
    printf("%s|%s|%u\n", id, status->domain_id, (unsigned)status->code);
}
