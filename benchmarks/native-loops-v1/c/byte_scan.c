#include "ops.h"

typedef struct { const uint8_t *data; size_t len; } slice;

static NOINLINE int64_t words(slice view) {
    int64_t count = 0;
    bool inside = false;
    for (size_t i = 0; i < view.len; i++) {
        CHECK(i < view.len);
        uint8_t byte = view.data[i];
        bool letter = byte != 32 && byte != 10;
        if (letter && !inside) count = add(count, 1);
        inside = letter;
    }
    return count;
}

int main(void) {
    static const char line[] = "the quick  brown fox\njumps over a lazy dog ";
    size_t len = sizeof line - 1;
    uint8_t *text = allocated(malloc(500 * len));
    for (size_t i = 0; i < 500; i++) memcpy(text + i * len, line, len);
    slice view = {text, 500 * len};
    int64_t total = 0;
    for (int64_t round = 0; round < 12000; round++) {
        KEEP();
        total = rem(add(add(total, words(view)), round), 1000003);
    }
    printf("%lld\n", (long long)total);
    free(text);
}
