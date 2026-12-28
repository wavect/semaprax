enum { CAPACITY = 2600, STEPS = 6000, KEY = 96, WIDTH = 16 };
typedef struct { char key[KEY]; int len; int64_t value; } model_entry;
static model_entry model[CAPACITY];
static int model_len, round_now, step_now;
static uint64_t seed;

static uint64_t next_random(void) {
    seed ^= seed << 13;
    seed ^= seed >> 7;
    seed ^= seed << 17;
    return seed >> 11;
}

static bool model_find(const char *key, int len, int *at) {
    int low = 0, high = model_len;
    while (low < high) {
        const int middle = (low + high) / 2, held = model[middle].len;
        const int both = held < len ? held : len;
        int order = both == 0 ? 0 : memcmp(model[middle].key, key, (size_t)both);
        if (order == 0) order = held - len;
        if (order == 0) {
            *at = middle;
            return true;
        }
        if (order < 0) low = middle + 1; else high = middle;
    }
    *at = low;
    return false;
}

static int some_key(char *key) {
    static const char *const starts[] = {
        "north-east/customer-", "south-west/order-", "customer/", "",
        "group-a/abcdefghijklmnop/", "group-b/abcdefghijklmnop/",
    };
    const unsigned bits = (unsigned)next_random(), number = (bits >> 8) % 3000;
    int len = 0;
    switch (round_now % 7) {
    case 0: return snprintf(key, KEY, "%05u", number);
    case 1: return snprintf(key, KEY, "word%u", number);
    case 2: return snprintf(key, KEY, "%s%u", starts[bits % 2], number);
    case 3: /* very short, with zeros */
        for (len = 0; len < (int)(bits % 6); ++len) key[len] = "\0a\xff"[(bits >> (8 + 2 * len)) % 3];
        return len;
    case 4: /* each a beginning of another */
        len = (int)(bits % 90);
        memset(key, 'a', (size_t)len);
        if (bits >> 8 & 1) key[len++] = (char)(bits >> 9);
        return len;
    case 5: return snprintf(key, KEY, "%s%u", starts[bits % 6], number % 600);
    default: /* zeros where a shorter text ends */
        len = 8 + (int)(bits % 6);
        memset(key, 0, (size_t)len);
        for (int at = 6; at < len; ++at) key[at] = (char)(bits >> (8 + at) & 1);
        return len;
    }
}
