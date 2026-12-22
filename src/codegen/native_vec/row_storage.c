/* One nested-vector row at rest. The outer vector is its only owner, so the
   row holds no authority entry; it regains one when it is moved out. */
typedef struct {
    spx_bytes_v1 *ptr;
    uint64_t len, capacity;
} spx_leaf_row_v1;
static __attribute__((unused)) uint32_t spx_leaf_width(uint32_t kind) {
    return kind == 10 ? 16 : kind > 16 ? 24 : 8;
}
