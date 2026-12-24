#include "ops.h"

typedef struct { char *data; size_t len, capacity; } text;

static void append(text *to, const char *from, size_t len) {
    CHECK(len <= SIZE_MAX / 2 - to->len);
    if (to->len + len + 1 > to->capacity) {
        to->capacity = 2 * (to->len + len + 1);
        to->data = allocated(realloc(to->data, to->capacity));
    }
    memcpy(to->data + to->len, from, len);
    to->len += len;
    to->data[to->len] = '\0';
}

static NOINLINE int64_t build(int64_t count) {
    text out = {0};
    for (int64_t i = 0; i < count; i++) {
        char digits[21];
        int len = snprintf(digits, sizeof digits, "%lld", (long long)i);
        CHECK(len > 0 && len < (int)sizeof digits);
        append(&out, digits, (size_t)len);
    }
    int64_t len = (int64_t)out.len;
    free(out.data);
    return len;
}

int main(void) {
    int64_t total = 0;
    for (int64_t round = 0; round < 4000; round++)
        total = add(total, build(add(1000, rem(round, 2))));
    printf("%lld\n", (long long)total);
}
