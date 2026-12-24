#include "ops.h"

typedef struct { const uint8_t *data; size_t len; } slice;

static NOINLINE int64_t commas(slice text) {
    int64_t count = 0;
    for (size_t index = 0; index < text.len; index++) {
        CHECK(index < text.len);
        if (text.data[index] == ',') count = add(count, 1);
    }
    return count;
}

int main(void) {
    static const char line[] = "alpha,beta,gamma,delta\n";
    size_t len = sizeof line - 1;
    uint8_t *text = allocated(malloc(10 * len));
    for (size_t i = 0; i < 10; i++) memcpy(text + i * len, line, len);
    slice view = {text, 10 * len};
    int64_t total = 0;
    for (int64_t round = 0; round < 40000; round++) {
        KEEP();
        total = rem(add(add(mul(total, 31), commas(view)), round), 1000003);
    }
    printf("%lld\n", (long long)total);
    free(text);
}
