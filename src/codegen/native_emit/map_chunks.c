/* The sorted sequence of both map profiles, as chunks of `map_ring.c` in
 * order. Up to SPX_MAP_CHUNK entries it is one ring without a directory; a
 * full chunk splits, so a change moves entries of one chunk at any size. Two
 * neighbours that together fill half a chunk or less are joined. Behind a
 * directory a chunk is full at `spx_rows_full` entries: a change moves entries
 * of one chunk and shifts the shorter side of the rank directory. */
#define SPX_MAP_CHUNK UINT64_C(256)

typedef struct spx_map_chunk {
    spx_map_ring ring;
    uint64_t len;
} spx_map_chunk;

typedef struct spx_map_rows {
    spx_map_chunk only;    /* the whole sequence while `count` is 0 */
    spx_map_chunk *chunks; /* `count` of `room` chunks, none of them empty */
    uint64_t *starts;      /* first ranks relative to starts[0], modulo 2^64 */
    uint64_t count, room;
} spx_map_rows;

/* An entry of the sequence, or the place for one: `at` in `chunk`. */
typedef struct spx_map_place {
    uint64_t chunk, at;
} spx_map_place;

static uint64_t spx_rows_full(const spx_map_rows *rows) {
    return rows->count < 64 ? 64 : rows->count < 256 ? 128 : rows->count < 1024 ? 256 : 512;
}

/* Unsigned subtraction recovers the logical rank even across wraparound:
 * all live ranks span at most 1,048,576 positions. */
static uint64_t spx_rows_start(const spx_map_rows *rows, uint64_t chunk) {
    return rows->starts[chunk] - rows->starts[0];
}

/* Changing one chunk's length by delta shifts all later ranks. Moving the
 * prefix including the origin in the opposite direction has the same effect.
 * A prepend touches just the origin and an append touches nothing. */
static void spx_rows_shift(spx_map_rows *rows, uint64_t chunk, uint64_t delta) {
    const uint64_t split = chunk + 1;
    if (split < rows->count - split) {
        for (uint64_t i = 0; i < split; ++i) rows->starts[i] -= delta;
    } else {
        for (uint64_t i = split; i < rows->count; ++i) rows->starts[i] += delta;
    }
}

/* The chunk that holds `rank`, or the last one for the rank at the end. */
static uint64_t spx_rows_chunk(const spx_map_rows *rows, uint64_t rank) {
    uint64_t low = 0, high = rows->count;
    while (high - low > 1) {
        uint64_t middle = low + (high - low) / 2;
        if (spx_rows_start(rows, middle) <= rank) low = middle; else high = middle;
    }
    return low;
}

static inline spx_map_chunk *spx_rows_chunk_at(const spx_map_rows *rows, uint64_t chunk) {
    return rows->count == 0 ? (spx_map_chunk *)&rows->only : &rows->chunks[chunk];
}

static inline void *spx_rows_entry(const spx_map_rows *rows, size_t width, spx_map_place place) {
    const spx_map_ring *ring = &spx_rows_chunk_at(rows, place.chunk)->ring;
    return ring->data + spx_ring_slot(ring, place.at) * width;
}

static __attribute__((unused)) void *spx_rows_at(const spx_map_rows *rows, size_t width, uint64_t rank) {
    const spx_map_chunk *chunk = &rows->only;
    if (rows->count != 0) {
        uint64_t at = spx_rows_chunk(rows, rank);
        chunk = &rows->chunks[at];
        rank -= spx_rows_start(rows, at);
    }
    return chunk->ring.data + spx_ring_slot(&chunk->ring, rank) * width;
}

typedef int spx_rows_order(const void *entry, const void *key);

/* The place of `key`, or the one where it belongs. `edge` predicts the first
 * comparison: 1 the last entry, -1 the first one, 0 no prediction. With `steady`
 * the halving takes no branch on a comparison: that suits an order that costs
 * less than a wrong prediction. */
static inline __attribute__((always_inline)) bool spx_rows_search(
    const spx_map_rows *rows, size_t width, uint64_t len, int edge,
    bool steady, spx_rows_order *order, const void *key, spx_map_place *out
) {
    *out = (spx_map_place){0, 0};
    if (len == 0) return false;
    if (edge != 0) {
        spx_map_place end = {0, 0};
        if (edge > 0) {
            end.chunk = rows->count == 0 ? 0 : rows->count - 1;
            end.at = spx_rows_chunk_at(rows, end.chunk)->len - 1;
        }
        int found = order(spx_rows_entry(rows, width, end), key);
        if (found == 0 || (found < 0) == (edge > 0)) {
            if (found < 0) ++end.at;
            *out = end;
            return found == 0;
        }
    }
    uint64_t first = 0;
    for (uint64_t left = rows->count; left > 1;) {
        const uint64_t half = left / 2;
        const spx_map_ring *ring = &rows->chunks[first + half].ring;
        const int found = order(ring->data + ring->head * width, key);
        if (steady) {
            first += half & -(uint64_t)(found <= 0);
            left -= half;
        } else if (found <= 0) {
            first += half;
            left -= half;
        } else {
            left = half;
        }
    }
    const spx_map_chunk *chunk = spx_rows_chunk_at(rows, first);
    const unsigned char *data = chunk->ring.data;
    const uint64_t head = chunk->ring.head, allocated = chunk->ring.allocated;
    uint64_t at = 0;
    for (uint64_t left = chunk->len; left > 1;) {
        const uint64_t half = left / 2;
        uint64_t slot = head + at + half;
        slot -= allocated & -(uint64_t)(slot >= allocated);
        const int found = order(data + slot * width, key);
        if (steady) {
            at += half & -(uint64_t)(found <= 0);
            left -= half;
        } else if (found == 0) {
            *out = (spx_map_place){first, at + half};
            return true;
        } else if (found < 0) {
            at += half;
            left -= half;
        } else {
            left = half;
        }
    }
    int found = order(data + spx_ring_slot(&chunk->ring, at) * width, key);
    *out = (spx_map_place){first, at + (uint64_t)(found < 0)};
    return found == 0;
}

/* The prediction after an entry goes to `place`. */
static int spx_rows_edge(const spx_map_rows *rows, uint64_t len, spx_map_place place) {
    const uint64_t start = rows->count == 0 ? 0 : spx_rows_start(rows, place.chunk);
    const uint64_t rank = start + place.at;
    return rank == len ? 1 : rank == 0 ? -1 : 0;
}

/* Room for one more chunk. Without memory, change nothing and give false. */
static bool spx_rows_reserve(spx_map_rows *rows) {
    if (rows->count < rows->room) return true;
    uint64_t room = rows->room == 0 ? 8 : 2 * rows->room;
    spx_map_chunk *chunks = malloc(room * sizeof(spx_map_chunk));
    uint64_t *starts = malloc(room * sizeof(uint64_t));
    if (!chunks || !starts) {
        free(chunks);
        free(starts);
        return false;
    }
    if (rows->count == 0) {
        chunks[0] = rows->only;
        starts[0] = 0;
        rows->count = 1;
        rows->only = (spx_map_chunk){0};
    } else {
        memcpy(chunks, rows->chunks, rows->count * sizeof(spx_map_chunk));
        memcpy(starts, rows->starts, rows->count * sizeof(uint64_t));
        free(rows->chunks);
        free(rows->starts);
    }
    rows->chunks = chunks;
    rows->starts = starts;
    rows->room = room;
    return true;
}

static void spx_rows_open(spx_map_rows *rows, uint64_t at, spx_map_chunk chunk, uint64_t start) {
    uint64_t tail = rows->count - at;
    memmove(rows->chunks + at + 1, rows->chunks + at, tail * sizeof(spx_map_chunk));
    memmove(rows->starts + at + 1, rows->starts + at, tail * sizeof(uint64_t));
    rows->chunks[at] = chunk;
    rows->starts[at] = start;
    ++rows->count;
}

static void spx_rows_close(spx_map_rows *rows, uint64_t at) {
    uint64_t tail = rows->count - at - 1;
    free(rows->chunks[at].ring.data);
    memmove(rows->chunks + at, rows->chunks + at + 1, tail * sizeof(spx_map_chunk));
    memmove(rows->starts + at, rows->starts + at + 1, tail * sizeof(uint64_t));
    --rows->count;
}

/* The entries of `chunk` from `from` on, in order, at `to`. */
static void spx_chunk_copy(unsigned char *to, const spx_map_chunk *chunk, size_t width,
                           uint64_t from) {
    uint64_t count = chunk->len - from;
    if (count == 0) return;
    uint64_t slot = spx_ring_slot(&chunk->ring, from), first = chunk->ring.allocated - slot;
    if (first > count) first = count;
    memcpy(to, chunk->ring.data + slot * width, first * width);
    if (count > first) memcpy(to + first * width, chunk->ring.data, (count - first) * width);
}

/* Make room at `place`, which a search gave, and give the entry for the caller
 * to fill. The caller checked len < capacity. Without memory, change nothing
 * and give NULL. */
static void *spx_rows_insert(spx_map_rows *rows, size_t width, uint64_t capacity, uint64_t len,
                             spx_map_place place) {
    if (rows->count == 0 && len < SPX_MAP_CHUNK) {
        if (capacity > SPX_MAP_CHUNK) capacity = SPX_MAP_CHUNK;
        if (!spx_ring_insert(&rows->only.ring, width, capacity, len, place.at)) return NULL;
        rows->only.len = len + 1;
        return spx_rows_entry(rows, width, place);
    }
    if (!spx_rows_reserve(rows)) return NULL;
    const uint64_t full = spx_rows_full(rows), held = rows->chunks[place.chunk].len;
    if (held >= full) {
        spx_map_chunk added = {0};
        const bool last = place.at == held && place.chunk + 1 == rows->count;
        if (last || (place.at == 0 && place.chunk == 0)) {
            /* At an end: the full chunk stays, so sorted input packs. */
            if (!spx_ring_insert(&added.ring, width, full, 0, 0)) return NULL;
            place = (spx_map_place){last ? rows->count : 0, 0};
            spx_rows_open(rows, place.chunk, added, rows->starts[0] + (last ? len : 0));
        } else {
            const uint64_t half = held / 2;
            added.ring.data = malloc(held * width);
            if (!added.ring.data) return NULL;
            added.ring.allocated = held;
            added.len = held - half;
            spx_chunk_copy(added.ring.data, &rows->chunks[place.chunk], width, half);
            rows->chunks[place.chunk].len = half;
            spx_rows_open(rows, place.chunk + 1, added, rows->starts[place.chunk] + half);
            if (place.at > half) {
                ++place.chunk;
                place.at -= half;
            }
        }
    }
    spx_map_chunk *chunk = &rows->chunks[place.chunk];
    /* A chunk opened at an end, or emptied, has its room already. */
    if (chunk->len != 0 && !spx_ring_insert(&chunk->ring, width, full, chunk->len, place.at))
        return NULL;
    ++chunk->len;
    spx_rows_shift(rows, place.chunk, 1);
    return spx_rows_entry(rows, width, place);
}

/* Join the chunks `at` and `at + 1` where they fill half of `full` or less.
 * Without memory both stay, which changes no result. */
static __attribute__((unused)) void spx_rows_join(spx_map_rows *rows, size_t width, uint64_t full,
                                                  uint64_t at) {
    if (at + 1 >= rows->count) return;
    spx_map_chunk *left = &rows->chunks[at], *right = left + 1;
    if (left->len + right->len > full / 2) return;
    unsigned char *data = malloc(full * width);
    if (!data) return;
    spx_chunk_copy(data, left, width, 0);
    spx_chunk_copy(data + left->len * width, right, width, 0);
    free(left->ring.data);
    left->ring = (spx_map_ring){data, 0, full};
    left->len += right->len;
    spx_rows_close(rows, at + 1);
}

/* The caller released the entry at `place`. */
static __attribute__((unused)) void spx_rows_erase(spx_map_rows *rows, size_t width, uint64_t len,
                                                   spx_map_place place) {
    if (rows->count == 0) {
        spx_ring_erase(&rows->only.ring, width, len, place.at);
        rows->only.len = len - 1;
        return;
    }
    const uint64_t at = place.chunk;
    spx_map_chunk *chunk = &rows->chunks[at];
    spx_ring_erase(&chunk->ring, width, chunk->len, place.at);
    --chunk->len;
    spx_rows_shift(rows, at, UINT64_MAX);
    if (chunk->len == 0 && rows->count > 1) {
        spx_rows_close(rows, at);
        return;
    }
    const uint64_t full = spx_rows_full(rows);
    if (chunk->len > full / 2) return;
    spx_rows_join(rows, width, full, at);
    if (at != 0) spx_rows_join(rows, width, full, at - 1);
}

static void spx_rows_free(spx_map_rows *rows) {
    free(rows->only.ring.data);
    for (uint64_t at = 0; at < rows->count; ++at) free(rows->chunks[at].ring.data);
    free(rows->chunks);
    free(rows->starts);
}

/* A text key. `lead` is its first eight bytes as a number that orders like
 * them, with zeros after a shorter text. An entry keeps the lead of its key, so
 * most comparisons read only the entry. The text needs no header. */
typedef struct spx_map_text_key {
    const char *text;
    uint64_t len, lead;
} spx_map_text_key;

static __attribute__((unused)) spx_map_text_key spx_map_text_key_of(const char *text, uint64_t len) {
    uint64_t lead = 0;
    if (len >= 8) {
        for (uint64_t at = 0; at < 8; ++at) lead = lead << 8 | (unsigned char)text[at];
    } else {
        for (uint64_t at = 0; at < len; ++at) lead = lead << 8 | (unsigned char)text[at];
        if (len != 0) lead <<= 8 * (8 - len);
    }
    return (spx_map_text_key){text, len, lead};
}

static __attribute__((unused)) inline int spx_map_text_order(
    const char *held, uint64_t lead, const spx_map_text_key *key
) {
    if (lead != key->lead) return lead < key->lead ? -1 : 1;
    const uint64_t len = spx_string_length_v10(held), shared = len < key->len ? len : key->len;
    /* Equal leads: the first eight bytes are the same. */
    const int order = shared > 8 ? memcmp(held + 8, key->text + 8, (size_t)shared - 8) : 0;
    return order != 0 ? (order < 0 ? -1 : 1) : (len > key->len) - (len < key->len);
}
