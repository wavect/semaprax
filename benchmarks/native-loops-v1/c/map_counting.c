#include "ops.h"

// A sorted array with binary search, the order the SEMAPRAX map also keeps.
typedef struct { char *key; size_t key_len; int64_t value; } entry;
typedef struct { entry *entries; size_t len, capacity; } map;

static int order(const char *a, size_t a_len, const char *b, size_t b_len) {
    int first = memcmp(a, b, a_len < b_len ? a_len : b_len);
    return first != 0 ? first : (a_len > b_len) - (a_len < b_len);
}

static void count_key(map *counts, const char *key, size_t len, int64_t delta) {
    size_t low = 0, high = counts->len;
    while (low < high) {
        size_t middle = low + (high - low) / 2;
        entry *found = &counts->entries[middle];
        int side = order(found->key, found->key_len, key, len);
        if (side == 0) {
            found->value = add(found->value, delta);
            return;
        }
        if (side < 0) low = middle + 1; else high = middle;
    }
    if (counts->len == counts->capacity) fail("map is full");
    memmove(&counts->entries[low + 1], &counts->entries[low], (counts->len - low) * sizeof(entry));
    char *copy = allocated(malloc(len + 1));
    memcpy(copy, key, len + 1);
    counts->entries[low] = (entry){copy, len, delta};
    counts->len++;
}

static NOINLINE int64_t count(int64_t rounds) {
    map counts = {allocated(malloc(256 * sizeof(entry))), 0, 256};
    int64_t seed = 7, check = 0;
    for (int64_t i = 0; i < rounds; i++) {
        seed = rem(add(mul(seed, 1103), 12345), 65536);
        char key[21];
        int len = snprintf(key, sizeof key, "%lld", (long long)rem(seed, 200));
        CHECK(len > 0 && len < (int)sizeof key);
        count_key(&counts, key, (size_t)len, 1);
    }
    for (size_t i = 0; i < counts.len; i++) {
        check = rem(add(mul(check, 31), counts.entries[i].value), 1000003);
        free(counts.entries[i].key);
    }
    free(counts.entries);
    return check;
}

int main(void) { printf("%lld\n", (long long)count(2000000)); }
