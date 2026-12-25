/* The sorted sequence of both map profiles, as chunks of `map_ring.c` in
 * order. Up to SPX_MAP_CHUNK entries it is one ring without a directory; a
 * full chunk splits, so a change moves entries of one chunk at any size. Two
 * neighbours that together fill half a chunk or less are joined. */
#define SPX_MAP_CHUNK UINT64_C(512)

typedef struct spx_map_chunk {
    spx_map_ring ring;
    uint64_t len;
} spx_map_chunk;

typedef struct spx_map_rows {
    spx_map_chunk only;    /* the whole sequence while `count` is 0 */
    spx_map_chunk *chunks; /* `count` of `room` chunks, none of them empty */
    uint64_t *starts;      /* the rank of the first entry of each chunk */
    uint64_t count, room;
} spx_map_rows;

/* The chunk that holds `rank`, or the last one for the rank at the end. */
static uint64_t spx_rows_chunk(const spx_map_rows *rows, uint64_t rank) {
    uint64_t low = 0, high = rows->count;
    while (high - low > 1) {
        uint64_t middle = low + (high - low) / 2;
        if (rows->starts[middle] <= rank) low = middle; else high = middle;
    }
    return low;
}

static void *spx_rows_at(const spx_map_rows *rows, size_t width, uint64_t rank) {
    const spx_map_chunk *chunk = &rows->only;
    if (rows->count != 0) {
        uint64_t at = spx_rows_chunk(rows, rank);
        chunk = &rows->chunks[at];
        rank -= rows->starts[at];
    }
    return chunk->ring.data + spx_ring_slot(&chunk->ring, rank) * width;
}

typedef int spx_rows_order(const void *entry, const void *key);

/* `key` between `low` and `high` in one chunk, by its rank there. */
static inline __attribute__((always_inline)) bool spx_chunk_search(
    const spx_map_ring *ring, size_t width, uint64_t low, uint64_t high,
    spx_rows_order *order, const void *key, uint64_t *rank
) {
    const unsigned char *data = ring->data;
    const uint64_t head = ring->head, allocated = ring->allocated;
    while (low < high) {
        uint64_t middle = low + (high - low) / 2, slot = head + middle;
        int found = order(data + (slot < allocated ? slot : slot - allocated) * width, key);
        if (found == 0) {
            *rank = middle;
            return true;
        }
        if (found < 0) low = middle + 1; else high = middle;
    }
    *rank = low;
    return false;
}

/* The rank of `key`, or the one where it belongs. `edge` predicts the first
 * comparison: 1 the last entry, -1 the first one, 0 no prediction. `out` is
 * NULL for a caller that only asks whether the key is there. */
static inline __attribute__((always_inline)) bool spx_rows_search(
    const spx_map_rows *rows, size_t width, uint64_t len, int edge,
    spx_rows_order *order, const void *key, uint64_t *out
) {
    uint64_t ignored, *rank = out != NULL ? out : &ignored;
    uint64_t low = 0, high = len;
    if (edge != 0 && len != 0) {
        uint64_t end = edge > 0 ? len - 1 : 0;
        int found = order(spx_rows_at(rows, width, end), key);
        if (found == 0) {
            *rank = end;
            return true;
        }
        if (found < 0) low = end + 1; else high = end;
    }
    if (rows->count == 0)
        return spx_chunk_search(&rows->only.ring, width, low, high, order, key, rank);
    if (low == high) {
        *rank = low;
        return false;
    }
    uint64_t first = 0, last = rows->count;
    while (last - first > 1) {
        uint64_t middle = first + (last - first) / 2;
        const spx_map_ring *ring = &rows->chunks[middle].ring;
        int found = order(ring->data + ring->head * width, key);
        if (found == 0) {
            *rank = rows->starts[middle];
            return true;
        }
        if (found < 0) first = middle; else last = middle;
    }
    const spx_map_chunk *chunk = &rows->chunks[first];
    const uint64_t base = rows->starts[first];
    bool found = spx_chunk_search(&chunk->ring, width, 0, chunk->len, order, key, rank);
    *rank += base;
    return found;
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

/* Make place for an entry at `rank`, which the caller fills. The caller checked
 * len < capacity. Without memory, change nothing and give false. */
static bool spx_rows_insert(spx_map_rows *rows, size_t width, uint64_t capacity, uint64_t len,
                            uint64_t rank) {
    if (capacity > SPX_MAP_CHUNK) capacity = SPX_MAP_CHUNK;
    if (rows->count == 0 && len < SPX_MAP_CHUNK) {
        if (!spx_ring_insert(&rows->only.ring, width, capacity, len, rank)) return false;
        rows->only.len = len + 1;
        return true;
    }
    if (!spx_rows_reserve(rows)) return false;
    uint64_t at = spx_rows_chunk(rows, rank), place = rank - rows->starts[at];
    if (rows->chunks[at].len == SPX_MAP_CHUNK) {
        spx_map_chunk added = {0};
        if (place == SPX_MAP_CHUNK) {
            /* At the very end: the full chunk stays, so sorted input packs. */
            if (!spx_ring_insert(&added.ring, width, capacity, 0, 0)) return false;
            added.len = 1;
            spx_rows_open(rows, at + 1, added, rank);
            return true;
        }
        if (rank == 0) {
            if (!spx_ring_insert(&added.ring, width, capacity, 0, 0)) return false;
            added.len = 1;
            spx_rows_open(rows, 0, added, 0);
            for (uint64_t next = 1; next < rows->count; ++next) ++rows->starts[next];
            return true;
        }
        const uint64_t half = SPX_MAP_CHUNK / 2;
        added.ring.data = malloc(SPX_MAP_CHUNK * width);
        if (!added.ring.data) return false;
        added.ring.allocated = SPX_MAP_CHUNK;
        added.len = SPX_MAP_CHUNK - half;
        spx_chunk_copy(added.ring.data, &rows->chunks[at], width, half);
        rows->chunks[at].len = half;
        spx_rows_open(rows, at + 1, added, rows->starts[at] + half);
        if (place > half) {
            ++at;
            place -= half;
        }
    }
    spx_map_chunk *chunk = &rows->chunks[at];
    if (!spx_ring_insert(&chunk->ring, width, capacity, chunk->len, place)) return false;
    ++chunk->len;
    for (uint64_t next = at + 1; next < rows->count; ++next) ++rows->starts[next];
    return true;
}

/* Join the chunks `at` and `at + 1` where they fill half a chunk or less.
 * Without memory both stay, which changes no result. */
static __attribute__((unused)) void spx_rows_join(spx_map_rows *rows, size_t width, uint64_t at) {
    if (at + 1 >= rows->count) return;
    spx_map_chunk *left = &rows->chunks[at], *right = left + 1;
    if (left->len + right->len > SPX_MAP_CHUNK / 2) return;
    unsigned char *data = malloc(SPX_MAP_CHUNK * width);
    if (!data) return;
    spx_chunk_copy(data, left, width, 0);
    spx_chunk_copy(data + left->len * width, right, width, 0);
    free(left->ring.data);
    left->ring = (spx_map_ring){data, 0, SPX_MAP_CHUNK};
    left->len += right->len;
    spx_rows_close(rows, at + 1);
}

/* The caller released the entry at `rank`. */
static __attribute__((unused)) void spx_rows_erase(spx_map_rows *rows, size_t width, uint64_t len,
                                                   uint64_t rank) {
    if (rows->count == 0) {
        spx_ring_erase(&rows->only.ring, width, len, rank);
        rows->only.len = len - 1;
        return;
    }
    uint64_t at = spx_rows_chunk(rows, rank);
    spx_map_chunk *chunk = &rows->chunks[at];
    spx_ring_erase(&chunk->ring, width, chunk->len, rank - rows->starts[at]);
    --chunk->len;
    for (uint64_t next = at + 1; next < rows->count; ++next) --rows->starts[next];
    if (chunk->len == 0 && rows->count > 1) {
        spx_rows_close(rows, at);
        return;
    }
    if (chunk->len > SPX_MAP_CHUNK / 2) return;
    spx_rows_join(rows, width, at);
    if (at != 0) spx_rows_join(rows, width, at - 1);
}

static void spx_rows_free(spx_map_rows *rows) {
    free(rows->only.ring.data);
    for (uint64_t at = 0; at < rows->count; ++at) free(rows->chunks[at].ring.data);
    free(rows->chunks);
    free(rows->starts);
}
