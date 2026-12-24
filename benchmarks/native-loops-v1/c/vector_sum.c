#include "ops.h"

typedef struct { int64_t *data; size_t len, capacity; } vec;

static NOINLINE int64_t sum(const vec *values) {
    int64_t total = 0;
    size_t len = values->len;
    for (size_t i = 0; i < len; i++) {
        CHECK(i < values->len);
        total = add(total, values->data[i]);
    }
    return total;
}

int main(void) {
    vec values = {allocated(malloc(4096 * sizeof(int64_t))), 0, 4096};
    int64_t seed = 7, total = 0;
    for (int64_t i = 0; i < 4096; i++) {
        seed = rem(add(mul(seed, 1103), 12345), 65536);
        CHECK(values.len < values.capacity);
        values.data[values.len++] = seed;
    }
    for (int64_t round = 0; round < 60000; round++) {
        KEEP();
        total = rem(add(add(total, sum(&values)), round), 1000003);
    }
    printf("%lld\n", (long long)total);
    free(values.data);
}
