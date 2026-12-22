#include "ops.h"

#ifdef CHECKED
static int depth; // SEMAPRAX stops at 256 frames.
#define ENTER() do { if (depth >= 256) fail("call depth"); depth++; } while (0)
#define LEAVE() (depth--)
#else
#define ENTER() ((void)0)
#define LEAVE() ((void)0)
#endif

static int64_t fib(int64_t n) {
    ENTER();
    int64_t result = n < 2 ? n : add(fib(sub(n, 1)), fib(sub(n, 2)));
    LEAVE();
    return result;
}

int main(void) { printf("%lld\n", (long long)fib(38)); }
