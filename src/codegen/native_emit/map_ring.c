/* Private storage shared by the two sorted map profiles. Ranks are logical,
 * and only live entries own their contents. All sizes are bounded by 1,048,576
 * times the size of one fixed-width entry. */
typedef struct spx_map_ring {
    unsigned char *data;
    uint64_t *leads; /* with text keys, one for each slot, behind `data` */
    uint32_t head, allocated; /* at most a chunk, so that four words hold it */
} spx_map_ring;

/* A block without entries. Without memory, change nothing and give false. */
static bool spx_ring_open(spx_map_ring *ring, size_t width, bool text, uint64_t allocated) {
    unsigned char *data = malloc(allocated * (width + (text ? sizeof(uint64_t) : 0)));
    if (!data) return false;
    *ring = (spx_map_ring){
        data, text ? (uint64_t *)(void *)(data + allocated * width) : NULL, 0, (uint32_t)allocated
    };
    return true;
}

static uint64_t spx_ring_slot(const spx_map_ring *ring, uint64_t rank) {
    uint64_t slot = (uint64_t)ring->head + rank;
    return slot < ring->allocated ? slot : slot - ring->allocated;
}

/* Move a logical range one position, respecting overlap even when either
 * span wraps. Consume the prefix when shifting left, the suffix otherwise. */
static void spx_ring_move(spx_map_ring *ring, size_t width, uint64_t to,
                          uint64_t from, uint64_t count) {
    while (count != 0) {
        bool left = to < from;
        uint64_t last = left ? 0 : count - 1;
        uint64_t dst = spx_ring_slot(ring, to + last);
        uint64_t src = spx_ring_slot(ring, from + last);
        uint64_t dst_room = left ? ring->allocated - dst : dst + 1;
        uint64_t src_room = left ? ring->allocated - src : src + 1;
        uint64_t span = dst_room < src_room ? dst_room : src_room;
        if (span > count) span = count;
        if (left) {
            to += span;
            from += span;
        } else {
            dst -= span - 1;
            src -= span - 1;
        }
        memmove(ring->data + dst * width, ring->data + src * width, span * width);
        if (ring->leads) memmove(ring->leads + dst, ring->leads + src, span * sizeof(uint64_t));
        count -= span;
    }
}

/* The `count` entries from `rank` on, in order, at `at` of a block from its start. */
static void spx_ring_copy(spx_map_ring *to, uint64_t at, const spx_map_ring *ring, size_t width,
                          uint64_t rank, uint64_t count) {
    if (count == 0) return;
    uint64_t slot = spx_ring_slot(ring, rank), first = ring->allocated - slot;
    if (first > count) first = count;
    memcpy(to->data + at * width, ring->data + slot * width, first * width);
    if (ring->leads) memcpy(to->leads + at, ring->leads + slot, first * sizeof(uint64_t));
    if (count == first) return;
    memcpy(to->data + (at + first) * width, ring->data, (count - first) * width);
    if (ring->leads)
        memcpy(to->leads + at + first, ring->leads, (count - first) * sizeof(uint64_t));
}

/* Caller checked len < capacity. Linearize only on geometric growth. Without
 * memory for it, change nothing and give false. */
static bool spx_ring_insert(spx_map_ring *ring, size_t width, bool text, uint64_t capacity,
                            uint64_t len, uint64_t rank) {
    if (len == ring->allocated) {
        uint64_t grown = len == 0 ? 8 : 2 * len;
        if (grown > capacity) grown = capacity;
        spx_map_ring wider;
        if (!spx_ring_open(&wider, width, text, grown)) return false;
        spx_ring_copy(&wider, 0, ring, width, 0, len);
        free(ring->data);
        *ring = wider;
    }
    if (rank < len - rank) {
        ring->head = ring->head == 0 ? ring->allocated - 1 : ring->head - 1;
        spx_ring_move(ring, width, 0, 1, rank);
    } else {
        spx_ring_move(ring, width, rank + 1, rank, len - rank);
    }
    return true;
}

/* Caller released the erased entry. Clear the vacated copy without dropping
 * it again. The rest of the entries stay in ascending logical rank order. */
static __attribute__((unused)) void spx_ring_erase(spx_map_ring *ring, size_t width,
                                                   uint64_t len, uint64_t rank) {
    uint64_t tail = len - rank - 1;
    if (rank < tail) {
        spx_ring_move(ring, width, 1, 0, rank);
        memset(ring->data + ring->head * width, 0, width);
        ring->head = (uint32_t)spx_ring_slot(ring, 1);
    } else {
        spx_ring_move(ring, width, rank, rank + 1, tail);
        memset(ring->data + spx_ring_slot(ring, len - 1) * width, 0, width);
    }
}
