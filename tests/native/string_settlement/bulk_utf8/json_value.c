/* Only the former leading string_from_str is needed as a control.
 * Later slices read that owned copy, never the watched foreign interval. */
static void check_json(const char *text, int64_t accepted, size_t pieces, size_t bytes) {
    struct spx_status_entry entries[8];
    struct spx_context context = {0};
    REQUIRE(spx_context_init(&context, 72, entries, 8, NULL, NULL, NULL));
    size_t length = strlen(text);
    /* Keep the watched interval separate from pooled compiler literals. */
    uint8_t storage[8193];
    REQUIRE(length < sizeof storage);
    memcpy(storage, text, length);
    spx_str_v1 input = {.data = storage, .len = length};
    int64_t result = -1;
    fixture_watch(input.data, length);
    REQUIRE(FIXTURE_PREVIOUS(&context, input, &result) == SPX_STATUS_SUCCESS);
    REQUIRE(result == (int64_t)length);
    REQUIRE(fixture_input_copy_bytes == length);
    fixture_watch(input.data, length);
    REQUIRE(FIXTURE_READ(&context, input, &result) == SPX_STATUS_SUCCESS);
    REQUIRE(result == accepted);
    REQUIRE(fixture_input_copy_calls == pieces);
    REQUIRE(fixture_input_copy_bytes == bytes);
    REQUIRE(context.call_depth == 0 && context.borrowed_str_depth == 0);
    fixture_watch(NULL, 0);
}

int main(void) {
    REQUIRE(fixture_binary_stdout());
    check_json("", 0, 0, 0);
    check_json("  []", 1, 0, 0);
    check_json("[ 1, 23 ]", 1, 2, 3);
    check_json("[1,]", 0, 1, 1);
    /* Two single-byte tokens, then one complete stable owner. The fourth
     * token must not reconstruct it again. */
    check_json("[1,2,3,4]", 1, 3, 11);
    check_json("{\"\xc3\xa9\": true}", 1, 2, 8);
    char padded[8193];
    memset(padded, ' ', sizeof padded);
    memcpy(padded + 4096, "null", 4);
    padded[8192] = 0;
    validation_reads = 0;
    check_json(padded, 1, 1, 4);
    REQUIRE(validation_reads >= 2 * 8192); /* both validated roots */
    /* Large strings originate inside the program. A foreign borrowed root
     * is independently bounded at 65,536 bytes. */
    struct spx_status_entry entries[8];
    struct spx_context context = {0};
    REQUIRE(spx_context_init(&context, 73, entries, 8, NULL, NULL, NULL));
    int64_t result = -1;
    REQUIRE(FIXTURE_LIMIT(&context, &result) == SPX_STATUS_SUCCESS);
    REQUIRE(result == 42 && context.call_depth == 0 && context.borrowed_str_depth == 0);
    (void)puts("native-ordinary-strings-settled");
    return 0;
}
