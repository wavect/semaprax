int main(void) {
    int result = spx_test_probe();
    if (result) return result;
    if (spx_test_live_allocations != 0) return 90;

    // A disconnected observer must not make every settlement check pass.
    uint64_t before = spx_test_total_allocations;
    uint8_t input = 42;
    spx_bytes_v1 value = spx_bytes_copy((spx_slice_u8_v1){ .ptr = &input, .len = 1 });
    if (spx_test_total_allocations - before != 1 || spx_test_live_allocations != 1) return 91;
    spx_bytes_drop(&value);
    return spx_test_live_allocations == 0 ? 0 : 92;
}
