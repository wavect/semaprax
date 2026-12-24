#include "ops.h"

int main(void) {
    int64_t hits = 0;
    for (int64_t i = 0; i < 12000; i++)
        for (int64_t j = 0; j < 12000; j++)
            if (rem(add(mul(i, j), j), 7) == 3) hits = add(hits, sub(i, j));
    printf("%lld\n", (long long)hits);
}
