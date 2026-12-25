/* The sorted sequence of both map profiles, as chunks of `map_ring.c` in
 * order. Up to SPX_MAP_CHUNK entries it is one ring without a directory; a
 * full chunk splits, so a change moves entries of one chunk at any size. Two
 * neighbours that together fill half a chunk or less are joined. Behind a
 * directory a chunk is full at `spx_rows_full` entries: a change moves entries
 * of one chunk and counts up the starts of the chunks after it, so few chunks
 * are short and many are long. */
#define SPX_MAP_CHUNK UINT64_C(256)

typedef struct spx_map_chunk {
    spx_map_ring ring;
    uint32_t len;
    uint32_t shared; /* the bytes at the start of all its text keys that `leads` leave out */
} spx_map_chunk;

/* The most bytes at the start of all text keys that `firsts` leave out. */
#define SPX_MAP_SHARED UINT64_C(64)

typedef struct spx_map_rows {
    spx_map_chunk only;    /* the whole sequence while `count` is 0 */
    spx_map_chunk *chunks; /* `count` of `room` chunks, none of them empty */
    uint64_t *starts;      /* the rank of the first entry of each chunk */
    uint64_t *firsts;      /* the lead of its text key, in the block of `starts` */
    uint64_t count, room;
    uint64_t shared;       /* every text key starts with `shared` bytes of `prefix` */
    char prefix[SPX_MAP_SHARED];
} spx_map_rows;

/* An entry of the sequence, or the place for one: `at` in `chunk`. */
typedef struct spx_map_place {
    uint64_t chunk, at;
} spx_map_place;

static uint64_t spx_rows_full(const spx_map_rows *rows) {
    return rows->count < 64 ? 64 : rows->count < 256 ? 128 : rows->count < 1024 ? 256 : 512;
}

/* The chunk that holds `rank`, or the last one for the rank at the end. */
static uint64_t spx_rows_chunk(const spx_map_rows *rows, uint64_t rank) {
    uint64_t low = 0, high = rows->count;
    while (high - low > 1) {
        uint64_t middle = low + (high - low) / 2;
        if (rows->starts[middle] <= rank) low = middle; else high = middle;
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
        rank -= rows->starts[at];
    }
    return chunk->ring.data + spx_ring_slot(&chunk->ring, rank) * width;
}

typedef int spx_rows_order(const void *entry, const void *key);

/* The place of `key`, or the one where it belongs. `edge` predicts the first
 * comparison: 1 the last entry, -1 the first one, 0 no prediction. The halving
 * takes no branch on a comparison, which costs less than a wrong prediction. */
static inline __attribute__((always_inline, unused)) bool spx_rows_search(
    const spx_map_rows *rows, size_t width, uint64_t len, int edge,
    spx_rows_order *order, const void *key, spx_map_place *out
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
        first += half & -(uint64_t)(found <= 0);
        left -= half;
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
        at += half & -(uint64_t)(found <= 0);
        left -= half;
    }
    int found = order(data + spx_ring_slot(&chunk->ring, at) * width, key);
    *out = (spx_map_place){first, at + (uint64_t)(found < 0)};
    return found == 0;
}

/* The prediction after an entry goes to `place`. */
static int spx_rows_edge(const spx_map_rows *rows, uint64_t len, spx_map_place place) {
    const uint64_t start = rows->count == 0 ? 0 : rows->starts[place.chunk];
    const uint64_t rank = start + place.at;
    return rank == len ? 1 : rank == 0 ? -1 : 0;
}

/* Room for one more chunk. Without memory, change nothing and give false. */
static bool spx_rows_reserve(spx_map_rows *rows) {
    if (rows->count < rows->room) return true;
    uint64_t room = rows->room == 0 ? 8 : 2 * rows->room;
    spx_map_chunk *chunks = malloc(room * sizeof(spx_map_chunk));
    uint64_t *starts = malloc(2 * room * sizeof(uint64_t));
    if (!chunks || !starts) {
        free(chunks);
        free(starts);
        return false;
    }
    if (rows->count == 0) {
        /* The leads of a sequence without a directory leave out as much. */
        chunks[0] = rows->only;
        starts[0] = 0;
        starts[room] = rows->only.ring.leads ? rows->only.ring.leads[rows->only.ring.head] : 0;
        rows->count = 1;
        rows->only = (spx_map_chunk){0};
    } else {
        memcpy(chunks, rows->chunks, rows->count * sizeof(spx_map_chunk));
        memcpy(starts, rows->starts, rows->count * sizeof(uint64_t));
        memcpy(starts + room, rows->firsts, rows->count * sizeof(uint64_t));
        free(rows->chunks);
        free(rows->starts);
    }
    rows->chunks = chunks;
    rows->starts = starts;
    rows->firsts = starts + room;
    rows->room = room;
    return true;
}

static void spx_rows_open(spx_map_rows *rows, uint64_t at, spx_map_chunk chunk, uint64_t start) {
    uint64_t tail = rows->count - at;
    memmove(rows->chunks + at + 1, rows->chunks + at, tail * sizeof(spx_map_chunk));
    memmove(rows->starts + at + 1, rows->starts + at, tail * sizeof(uint64_t));
    memmove(rows->firsts + at + 1, rows->firsts + at, tail * sizeof(uint64_t));
    rows->chunks[at] = chunk;
    rows->starts[at] = start;
    rows->firsts[at] = 0;
    ++rows->count;
}

static void spx_rows_close(spx_map_rows *rows, uint64_t at) {
    uint64_t tail = rows->count - at - 1;
    free(rows->chunks[at].ring.data);
    memmove(rows->chunks + at, rows->chunks + at + 1, tail * sizeof(spx_map_chunk));
    memmove(rows->starts + at, rows->starts + at + 1, tail * sizeof(uint64_t));
    memmove(rows->firsts + at, rows->firsts + at + 1, tail * sizeof(uint64_t));
    --rows->count;
}

/* The bytes of a text key, which need no header. */
typedef struct spx_map_text_key {
    const char *text;
    uint64_t len;
} spx_map_text_key;

/* The eight bytes of a text key behind its first `shared` ones, as a number that
 * orders like them, with zeros behind a shorter text. The leads of a chunk lie
 * together, apart from its entries, so a search reads few cache lines and one text. */
static __attribute__((unused)) uint64_t spx_map_lead(spx_map_text_key key, uint64_t shared) {
    if (key.len <= shared) return 0;
    const uint64_t left = key.len - shared;
    uint64_t lead = 0;
    if (key.len >= 8) {
        /* Of a short rest, read the last eight bytes and drop those before it. */
        const char *from = key.text + (left >= 8 ? shared : key.len - 8);
        for (uint64_t at = 0; at < 8; ++at) lead = lead << 8 | (unsigned char)from[at];
        return left >= 8 ? lead : lead << (8 * (8 - left));
    }
    for (uint64_t at = shared; at < key.len; ++at) lead = lead << 8 | (unsigned char)key.text[at];
    return lead << (8 * (8 - left));
}

/* The text key at `slot`. An entry starts with its text. */
static spx_map_text_key spx_ring_text(const spx_map_ring *ring, size_t width, uint64_t slot) {
    const char *held;
    memcpy(&held, ring->data + slot * width, sizeof(held));
    return (spx_map_text_key){held, spx_string_length_v10(held)};
}

/* The order of two keys that have their first `known` bytes in common, as far as
 * they are so long. `next` is the lead of `key` behind them. */
static __attribute__((unused)) int spx_map_text_order(
    spx_map_text_key held, const spx_map_text_key *key, uint64_t known, uint64_t next
) {
    const uint64_t lead = spx_map_lead(held, known);
    if (lead != next) return lead < next ? -1 : 1;
    known += 8;
    const uint64_t both = held.len < key->len ? held.len : key->len;
    const int order =
        both > known ? memcmp(held.text + known, key->text + known, (size_t)(both - known)) : 0;
    return order != 0 ? (order < 0 ? -1 : 1) : (held.len > key->len) - (held.len < key->len);
}

/* How many of the first `most` bytes of both texts are the same ones. */
static uint64_t spx_map_common(const char *a, const char *b, uint64_t most) {
    uint64_t same = 0;
    while (most - same >= 8 && memcmp(a + same, b + same, 8) == 0) same += 8;
    while (same < most && a[same] == b[same]) ++same;
    return same;
}

/* The bytes that all keys of a chunk share: those of the first and the last one. */
static uint64_t spx_chunk_common(const spx_map_chunk *chunk, size_t width) {
    const spx_map_ring *ring = &chunk->ring;
    const spx_map_text_key first = spx_ring_text(ring, width, ring->head);
    const spx_map_text_key last =
        spx_ring_text(ring, width, spx_ring_slot(ring, chunk->len - 1));
    const uint64_t most = first.len < last.len ? first.len : last.len;
    return spx_map_common(first.text, last.text, most < UINT32_MAX ? most : UINT32_MAX);
}

/* Give all keys of a chunk leads that leave out `shared` bytes. */
static void spx_chunk_leads(spx_map_chunk *chunk, size_t width, uint64_t shared) {
    chunk->shared = (uint32_t)shared;
    for (uint64_t rank = 0; rank < chunk->len; ++rank) {
        const uint64_t slot = spx_ring_slot(&chunk->ring, rank);
        chunk->ring.leads[slot] = spx_map_lead(spx_ring_text(&chunk->ring, width, slot), shared);
    }
}

/* Leave out more where all leads of a chunk are equal, as they then tell nothing. */
static void spx_chunk_settle(spx_map_chunk *chunk, size_t width) {
    const spx_map_ring *ring = &chunk->ring;
    if (ring->leads[ring->head] != ring->leads[spx_ring_slot(ring, chunk->len - 1)]) return;
    const uint64_t shared = spx_chunk_common(chunk, width);
    if (shared > chunk->shared) spx_chunk_leads(chunk, width, shared);
}

/* Note the lead of the first entry of a chunk. */
static void spx_rows_first(spx_map_rows *rows, size_t width, uint64_t at) {
    const spx_map_ring *ring = &rows->chunks[at].ring;
    rows->firsts[at] = spx_map_lead(spx_ring_text(ring, width, ring->head), rows->shared);
}

/* Compare the bytes of `key` behind `from` ones with those that others share: 0 if
 * it has them too, or -1 or 1 if it is below or above all of the others. */
static __attribute__((unused)) int spx_map_outside(
    const spx_map_text_key *key, const char *prefix, uint64_t from, uint64_t shared
) {
    const uint64_t both = key->len < shared ? key->len : shared;
    const int order =
        both > from ? memcmp(key->text + from, prefix + from, (size_t)(both - from)) : 0;
    return order != 0 ? (order < 0 ? -1 : 1) : -(int)(key->len < shared);
}

/* `spx_rows_search` for a text key: by the leads, and by the texts among equal ones. */
static __attribute__((unused)) bool spx_rows_text_search(
    const spx_map_rows *rows, size_t width, uint64_t len, int edge,
    const spx_map_text_key *key, spx_map_place *out
) {
    *out = (spx_map_place){0, 0};
    if (len == 0) return false;
    const uint64_t shared = rows->shared, end = rows->count == 0 ? 0 : rows->count - 1;
    int outside = spx_map_outside(key, rows->prefix, 0, shared);
    if (outside != 0) {
        if (outside > 0) *out = (spx_map_place){end, spx_rows_chunk_at(rows, end)->len};
        return false;
    }
    if (edge != 0) {
        const spx_map_chunk *chunk = spx_rows_chunk_at(rows, edge > 0 ? end : 0);
        const uint64_t at = edge > 0 ? chunk->len - 1 : 0;
        const int found = spx_map_text_order(
            spx_ring_text(&chunk->ring, width, spx_ring_slot(&chunk->ring, at)), key, shared,
            spx_map_lead(*key, shared));
        if (found == 0 || (found < 0) == (edge > 0)) {
            *out = (spx_map_place){edge > 0 ? end : 0, at + (uint64_t)(found < 0)};
            return found == 0;
        }
    }
    uint64_t lead = 0, first = 0;
    if (end != 0) {
        const uint64_t *firsts = rows->firsts;
        lead = spx_map_lead(*key, shared);
        for (uint64_t left = end + 1; left > 1;) {
            const uint64_t half = left / 2;
            first += half & -(uint64_t)(firsts[first + half] <= lead);
            left -= half;
        }
        if (first != 0 && firsts[first] == lead) {
            const uint64_t next = spx_map_lead(*key, shared + 8);
            uint64_t low = 0, high = first + 1;
            while (high - low > 1) {
                const uint64_t middle = low + (high - low) / 2;
                const spx_map_ring *ring = &rows->chunks[middle].ring;
                const spx_map_text_key held = spx_ring_text(ring, width, ring->head);
                if (firsts[middle] < lead || spx_map_text_order(held, key, shared + 8, next) <= 0)
                    low = middle;
                else
                    high = middle;
            }
            first = low;
        }
    }
    const spx_map_chunk *chunk = spx_rows_chunk_at(rows, first);
    const spx_map_ring *ring = &chunk->ring;
    if (chunk->shared != shared) {
        const spx_map_text_key held = spx_ring_text(ring, width, ring->head);
        outside = spx_map_outside(key, held.text, shared, chunk->shared);
        if (outside != 0) {
            *out = (spx_map_place){first, outside < 0 ? 0 : chunk->len};
            return false;
        }
    }
    if (end == 0 || chunk->shared != shared) lead = spx_map_lead(*key, chunk->shared);
    const uint64_t *leads = ring->leads;
    const uint64_t head = ring->head, allocated = ring->allocated, known = chunk->shared + 8;
    uint64_t at = 0;
    for (uint64_t left = chunk->len; left > 1;) {
        const uint64_t half = left / 2;
        uint64_t slot = head + at + half;
        slot -= allocated & -(uint64_t)(slot >= allocated);
        at += half & -(uint64_t)(leads[slot] <= lead);
        left -= half;
    }
    uint64_t slot = spx_ring_slot(ring, at);
    if (leads[slot] != lead) {
        *out = (spx_map_place){first, at + (uint64_t)(leads[slot] < lead)};
        return false;
    }
    const uint64_t next = spx_map_lead(*key, known);
    if (at != 0 && leads[spx_ring_slot(ring, at - 1)] == lead) {
        uint64_t low = 0, high = at + 1;
        while (high - low > 1) {
            const uint64_t middle = low + (high - low) / 2;
            slot = spx_ring_slot(ring, middle);
            if (leads[slot] < lead) {
                low = middle;
                continue;
            }
            const int found = spx_map_text_order(spx_ring_text(ring, width, slot), key, known, next);
            if (found == 0) {
                *out = (spx_map_place){first, middle};
                return true;
            }
            if (found < 0) low = middle; else high = middle;
        }
        at = low;
        slot = spx_ring_slot(ring, at);
        if (leads[slot] < lead) {
            *out = (spx_map_place){first, at + 1};
            return false;
        }
    }
    const int found = spx_map_text_order(spx_ring_text(ring, width, slot), key, known, next);
    *out = (spx_map_place){first, at + (uint64_t)(found < 0)};
    return found == 0;
}

/* Prepare for a new text key: `shared` counts the bytes that it has too. */
static void spx_rows_text_admit(spx_map_rows *rows, size_t width, uint64_t len,
                                const spx_map_text_key *key) {
    uint64_t most = key->len < SPX_MAP_SHARED ? key->len : SPX_MAP_SHARED;
    if (len == 0) {
        if (most != 0) memcpy(rows->prefix, key->text, (size_t)most);
        rows->shared = (uint32_t)most;
        spx_rows_chunk_at(rows, 0)->shared = (uint32_t)most;
        return;
    }
    if (most > rows->shared) most = rows->shared;
    const uint64_t shared = spx_map_common(key->text, rows->prefix, most);
    if (shared == rows->shared) return;
    rows->shared = (uint32_t)shared;
    if (rows->count == 0) spx_chunk_leads(&rows->only, width, shared);
    for (uint64_t at = 0; at < rows->count; ++at) spx_rows_first(rows, width, at);
}

/* Note the lead of a new text key at `place`. Its entry is not filled yet. */
static void spx_rows_text_note(spx_map_rows *rows, size_t width, spx_map_place place,
                               const spx_map_text_key *key) {
    spx_map_chunk *chunk = spx_rows_chunk_at(rows, place.chunk);
    spx_map_ring *ring = &chunk->ring;
    const uint64_t slot = spx_ring_slot(ring, place.at);
    if (chunk->shared != rows->shared) {
        /* The chunk had entries before: compare with one of them. */
        const uint64_t other = spx_ring_slot(ring, place.at == 0 ? 1 : 0);
        const uint64_t most = key->len < chunk->shared ? key->len : chunk->shared;
        const uint64_t shared =
            spx_map_common(key->text, spx_ring_text(ring, width, other).text, most);
        if (shared != chunk->shared) {
            chunk->shared = (uint32_t)shared;
            for (uint64_t rank = 0; rank < chunk->len; ++rank) {
                const uint64_t held = spx_ring_slot(ring, rank);
                if (held != slot)
                    ring->leads[held] = spx_map_lead(spx_ring_text(ring, width, held), shared);
            }
        }
    }
    ring->leads[slot] = spx_map_lead(*key, chunk->shared);
    if (rows->count != 0 && place.at == 0)
        rows->firsts[place.chunk] = spx_map_lead(*key, rows->shared);
}

/* Make room at `place`, which a search gave, and give the entry for the caller
 * to fill. `key` is its text key, or NULL for another one. The caller checked
 * len < capacity. Without memory, change no entry and give NULL. Inlined, a call
 * with NULL has no step for texts. */
static inline __attribute__((always_inline)) void *spx_rows_insert(spx_map_rows *rows, size_t width, uint64_t capacity, uint64_t len,
                             spx_map_place place, const spx_map_text_key *key) {
    const bool text = key != NULL;
    if (text) spx_rows_text_admit(rows, width, len, key);
    if (rows->count == 0 && len < SPX_MAP_CHUNK) {
        if (capacity > SPX_MAP_CHUNK) capacity = SPX_MAP_CHUNK;
        if (!spx_ring_insert(&rows->only.ring, width, text, capacity, len, place.at)) return NULL;
        rows->only.len = (uint32_t)(len + 1);
        if (text) spx_rows_text_note(rows, width, place, key);
        return spx_rows_entry(rows, width, place);
    }
    if (!spx_rows_reserve(rows)) return NULL;
    const uint64_t full = spx_rows_full(rows), held = rows->chunks[place.chunk].len;
    if (held >= full) {
        spx_map_chunk added = {0};
        const bool last = place.at == held && place.chunk + 1 == rows->count;
        if (last || (place.at == 0 && place.chunk == 0)) {
            /* At an end: the full chunk stays, so sorted input packs. */
            if (!spx_ring_insert(&added.ring, width, text, full, 0, 0)) return NULL;
            if (text) spx_chunk_settle(&rows->chunks[place.chunk], width);
            added.shared = (uint32_t)rows->shared;
            place = (spx_map_place){last ? rows->count : 0, 0};
            spx_rows_open(rows, place.chunk, added, last ? len : 0);
        } else {
            const uint64_t half = held / 2;
            if (!spx_ring_open(&added.ring, width, text, held)) return NULL;
            added.len = (uint32_t)(held - half);
            spx_ring_copy(&added.ring, 0, &rows->chunks[place.chunk].ring, width, half, added.len);
            added.shared = rows->chunks[place.chunk].shared;
            rows->chunks[place.chunk].len = (uint32_t)half;
            spx_rows_open(rows, place.chunk + 1, added, rows->starts[place.chunk] + half);
            if (text) {
                spx_chunk_settle(&rows->chunks[place.chunk], width);
                spx_chunk_settle(&rows->chunks[place.chunk + 1], width);
                spx_rows_first(rows, width, place.chunk + 1);
            }
            if (place.at > half) {
                ++place.chunk;
                place.at -= half;
            }
        }
    }
    spx_map_chunk *chunk = &rows->chunks[place.chunk];
    /* A chunk opened at an end, or emptied, has its room already. */
    if (chunk->len != 0 &&
        !spx_ring_insert(&chunk->ring, width, text, full, chunk->len, place.at))
        return NULL;
    ++chunk->len;
    for (uint64_t next = place.chunk + 1; next < rows->count; ++next) ++rows->starts[next];
    if (text) spx_rows_text_note(rows, width, place, key);
    return spx_rows_entry(rows, width, place);
}

/* Join the chunks `at` and `at + 1` where they fill half of `full` or less.
 * Without memory both stay, which changes no result. */
static __attribute__((unused)) void spx_rows_join(spx_map_rows *rows, size_t width, uint64_t full,
                                                  uint64_t at) {
    if (at + 1 >= rows->count) return;
    spx_map_chunk *left = &rows->chunks[at], *right = left + 1;
    if (left->len + right->len > full / 2) return;
    spx_map_ring joined;
    if (!spx_ring_open(&joined, width, left->ring.leads != NULL, full)) return;
    spx_ring_copy(&joined, 0, &left->ring, width, 0, left->len);
    spx_ring_copy(&joined, left->len, &right->ring, width, 0, right->len);
    free(left->ring.data);
    left->ring = joined;
    left->len += right->len;
    if (joined.leads) {
        /* Keys in order: what the outer two share, all share. */
        uint64_t shared = spx_chunk_common(left, width);
        if (shared > left->shared) shared = left->shared;
        if (shared > right->shared) shared = right->shared;
        if (shared != left->shared || shared != right->shared)
            spx_chunk_leads(left, width, shared);
    }
    spx_rows_close(rows, at + 1);
}

/* The caller released the entry at `place`. */
static __attribute__((unused)) void spx_rows_erase(spx_map_rows *rows, size_t width, uint64_t len,
                                                   spx_map_place place) {
    if (rows->count == 0) {
        spx_ring_erase(&rows->only.ring, width, len, place.at);
        rows->only.len = (uint32_t)(len - 1);
        return;
    }
    const uint64_t at = place.chunk;
    spx_map_chunk *chunk = &rows->chunks[at];
    spx_ring_erase(&chunk->ring, width, chunk->len, place.at);
    --chunk->len;
    for (uint64_t next = at + 1; next < rows->count; ++next) --rows->starts[next];
    if (chunk->len == 0 && rows->count > 1) {
        spx_rows_close(rows, at);
        return;
    }
    if (chunk->ring.leads && place.at == 0 && chunk->len != 0) spx_rows_first(rows, width, at);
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
