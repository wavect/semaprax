/* Private storage shared by the two sorted map profiles. Ranks are logical,
 * and only live entries own their contents. All sizes are bounded by 1,048,576
 * times the size of one fixed-width entry. */
typedef struct spx_map_ring {
    unsigned char *data;
    uint64_t head, allocated;
} spx_map_ring;

static uint64_t spx_ring_slot(const spx_map_ring *ring, uint64_t rank) {
    uint64_t slot = ring->head + rank;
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
        count -= span;
    }
}

/* Caller checked len < capacity. Linearize only on geometric growth. Without
 * memory for it, change nothing and give false. */
static bool spx_ring_insert(spx_map_ring *ring, size_t width, uint64_t capacity,
                            uint64_t len, uint64_t rank) {
    if (len == ring->allocated) {
        uint64_t grown = len == 0 ? 8 : 2 * len;
        if (grown > capacity) grown = capacity;
        unsigned char *data = malloc(grown * width);
        if (!data) return false;
        if (len != 0) {
            uint64_t first = len - ring->head;
            memcpy(data, ring->data + ring->head * width, first * width);
            if (ring->head != 0)
                memcpy(data + first * width, ring->data, ring->head * width);
            free(ring->data);
        }
        ring->data = data;
        ring->allocated = grown;
        ring->head = 0;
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
        ring->head = spx_ring_slot(ring, 1);
    } else {
        spx_ring_move(ring, width, rank, rank + 1, tail);
        memset(ring->data + spx_ring_slot(ring, len - 1) * width, 0, width);
    }
}
