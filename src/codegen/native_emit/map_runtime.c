/* Typed Map/Set v2: closed atoms; borrowed Strings copied into private storage. */
typedef union spx_map_atom_v2 { char *text; int64_t i64; int32_t i32; uint8_t u8; uint64_t usize; uint32_t character; float f32; double f64; bool boolean; } spx_map_atom_v2;
typedef struct spx_map_entry_v2 { spx_map_atom_v2 key, value; } spx_map_entry_v2;
typedef struct spx_map_v2 {
    uint64_t len, capacity;
    uint32_t key_tag, value_tag;
    spx_map_rows rows;
    int edge;
} spx_map_v2;
static spx_map_entry_v2 *spx_map_rank_v2(const spx_map_v2 *map, uint64_t rank) {
    return spx_rows_at(&map->rows, sizeof(spx_map_entry_v2), rank);
}
static __attribute__((unused)) spx_status_token spx_collection_failure_v2(struct spx_context *ctx, uint32_t code) {
    spx_status_token token=SPX_STATUS_SUCCESS;
    if (!spx_status_record_adapter(ctx,"semaprax.map.v2",code,SPX_STATUS_CLASS_ADAPTER,SPX_RETRYABILITY_FALSE,&token)) spx_runtime_invariant_failure("collection status unavailable");
    return token;
}
static __attribute__((unused)) spx_map_atom_v2 spx_collection_copy_v2(uint32_t tag, spx_map_atom_v2 atom) {
    if (tag==1) atom.text=spx_string_from_literal(atom.text,spx_string_length_v10(atom.text));
    return atom;
}
/* Whether a copy got its memory. Only a string can lack it. */
static __attribute__((unused)) bool spx_collection_copied_v2(uint32_t tag, spx_map_atom_v2 atom) { return tag!=1 || atom.text!=NULL; }
static __attribute__((unused)) void spx_collection_atom_drop_v2(uint32_t tag, spx_map_atom_v2 atom) { if (tag==1 && atom.text!=NULL) spx_string_drop(atom.text); }
static __attribute__((unused)) int spx_collection_order_v2(uint32_t tag, spx_map_atom_v2 a, spx_map_atom_v2 b) {
    if (tag==1) {uint64_t x=spx_string_length_v10(a.text),y=spx_string_length_v10(b.text),n=x<y?x:y;int order=n==0?0:memcmp(a.text,b.text,(size_t)n);return order!=0?(order<0?-1:1):(x<y?-1:(x>y?1:0));}
    if (tag==2) return a.i64<b.i64?-1:(a.i64>b.i64?1:0);
    if (tag==3) return a.boolean==b.boolean?0:(a.boolean?1:-1);
    spx_runtime_invariant_failure("invalid collection key tag");return 0;
}
typedef struct spx_map_key_v2 { uint32_t tag; spx_map_atom_v2 atom; } spx_map_key_v2;
static __attribute__((unused)) int spx_collection_entry_order_v2(const void *entry, const void *key) {
    const spx_map_key_v2 *wanted = key;
    return spx_collection_order_v2(wanted->tag, ((const spx_map_entry_v2 *)entry)->key, wanted->atom);
}
static int spx_collection_integer_order_v2(const void *entry, const void *key) {
    const int64_t held = ((const spx_map_entry_v2 *)entry)->key.i64, wanted = *(const int64_t *)key;
    return (held > wanted) - (held < wanted);
}
static __attribute__((unused)) spx_map_entry_v2 *spx_map_place_v2(const spx_map_v2 *map, spx_map_place place) {
    return spx_rows_entry(&map->rows, sizeof(spx_map_entry_v2), place);
}
static __attribute__((unused)) bool spx_collection_search_v2(
    const spx_map_v2 *map, spx_map_atom_v2 key, spx_map_place *out, bool updating
) {
    const int edge = updating ? map->edge : 0;
    if (map->key_tag == 2)
        return spx_rows_search(&map->rows, sizeof(spx_map_entry_v2), map->len, edge, true,
            spx_collection_integer_order_v2, &key.i64, out);
    const spx_map_key_v2 wanted = {map->key_tag, key};
    return spx_rows_search(&map->rows, sizeof(spx_map_entry_v2), map->len, edge, false,
        spx_collection_entry_order_v2, &wanted, out);
}
static __attribute__((unused)) bool spx_collection_find_v2(const spx_map_v2 *map, spx_map_atom_v2 key) {
    spx_map_place place;
    return spx_collection_search_v2(map, key, &place, false);
}
static __attribute__((unused)) spx_status_token spx_collection_new_v2(struct spx_context *ctx,uint32_t kt,uint32_t vt,uint64_t capacity,spx_map_v2 **out) {
    if(capacity>UINT64_C(65536))return spx_collection_failure_v2(ctx,3);
    spx_map_v2 *map=(spx_map_v2*)calloc(1,sizeof(*map));if(!map)return spx_string_memory_failure_v1(ctx);map->capacity=capacity;map->key_tag=kt;map->value_tag=vt;*out=map;return SPX_STATUS_SUCCESS;
}
static __attribute__((unused)) spx_status_token spx_collection_put_v2(struct spx_context *ctx,spx_map_v2 *map,spx_map_atom_v2 key,spx_map_atom_v2 value,bool add,spx_map_v2 **out) {
    spx_map_place place;
    if (spx_collection_search_v2(map, key, &place, true)) {
        spx_map_entry_v2 *entry = spx_map_place_v2(map, place);
        if (add) {
            int64_t old = entry->value.i64, v = value.i64;
            if ((v > 0 && old > INT64_MAX - v) || (v < 0 && old < INT64_MIN - v))
                return spx_collection_failure_v2(ctx, 4);
            value.i64 = old + v;
        }
        spx_map_atom_v2 copy = spx_collection_copy_v2(map->value_tag, value);
        if (!spx_collection_copied_v2(map->value_tag, copy)) return spx_string_memory_failure_v1(ctx);
        spx_collection_atom_drop_v2(map->value_tag, entry->value);
        entry->value = copy;
    } else {
        if (map->len == map->capacity) return spx_collection_failure_v2(ctx, 1);
        spx_map_atom_v2 key_copy = spx_collection_copy_v2(map->key_tag, key);
        spx_map_atom_v2 value_copy = spx_collection_copy_v2(map->value_tag, value);
        const int edge = spx_rows_edge(&map->rows, map->len, place);
        spx_map_entry_v2 *entry = NULL;
        if (spx_collection_copied_v2(map->key_tag, key_copy) &&
            spx_collection_copied_v2(map->value_tag, value_copy))
            entry = spx_rows_insert(&map->rows, sizeof(spx_map_entry_v2), map->capacity, map->len, place);
        if (entry == NULL) {
            spx_collection_atom_drop_v2(map->key_tag, key_copy);
            spx_collection_atom_drop_v2(map->value_tag, value_copy);
            return spx_string_memory_failure_v1(ctx);
        }
        map->edge = edge;
        *entry = (spx_map_entry_v2){key_copy, value_copy};
        ++map->len;
    }
    *out = map;
    return SPX_STATUS_SUCCESS;
}
static void spx_collection_drop_entry_v2(const spx_map_v2 *map, const spx_map_entry_v2 *entry) {
    spx_collection_atom_drop_v2(map->key_tag, entry->key);
    spx_collection_atom_drop_v2(map->value_tag, entry->value);
}
static __attribute__((unused)) spx_map_v2 *spx_collection_remove_v2(spx_map_v2 *map, spx_map_atom_v2 key) {
    spx_map_place place;
    if (!spx_collection_search_v2(map, key, &place, false)) return map;
    spx_collection_drop_entry_v2(map, spx_map_place_v2(map, place));
    spx_rows_erase(&map->rows, sizeof(spx_map_entry_v2), map->len, place);
    --map->len;
    return map;
}
static __attribute__((unused)) spx_map_atom_v2 spx_collection_get_v2(
    const spx_map_v2 *map, spx_map_atom_v2 key, spx_map_atom_v2 fallback
) {
    spx_map_place place;
    return spx_collection_copy_v2(map->value_tag,
        spx_collection_search_v2(map, key, &place, false) ? spx_map_place_v2(map, place)->value : fallback);
}
static __attribute__((unused)) spx_status_token spx_collection_at_v2(
    struct spx_context *ctx, const spx_map_v2 *map, uint64_t index, bool key, spx_map_atom_v2 *out
) {
    if (index >= map->len) return spx_collection_failure_v2(ctx, 2);
    const spx_map_entry_v2 *entry = spx_map_rank_v2(map, index);
    uint32_t tag = key ? map->key_tag : map->value_tag;
    spx_map_atom_v2 copy = spx_collection_copy_v2(tag, key ? entry->key : entry->value);
    if (!spx_collection_copied_v2(tag, copy)) return spx_string_memory_failure_v1(ctx);
    *out = copy;
    return SPX_STATUS_SUCCESS;
}
static __attribute__((unused)) void spx_map_drop_v2(spx_map_v2 *map) {
    if (!map) return;
    if (map->key_tag == 1 || map->value_tag == 1)
        for (uint64_t i = 0; i < map->len; ++i) spx_collection_drop_entry_v2(map, spx_map_rank_v2(map, i));
    spx_rows_free(&map->rows);
    free(map);
}
