//! Copies of records and variants between places whose size the compiler knows.
use super::*;

/// Most bytes that loads and stores copy. V8 calls out for `memory.copy`, which takes
/// longer than 12 loads and stores.
const MAX_STORED_COPY: u32 = 64;

impl Emitter<'_> {
    /// Copies the `size` bytes of a `ty`, which may overlap: every load comes before the
    /// first store. No loop copies a fixed array.
    pub(super) fn copy_bytes(
        &mut self,
        ty: &ResolvedType,
        destination: Pointer,
        source: Pointer,
        size: u32,
    ) {
        if size > MAX_STORED_COPY || matches!(ty, ResolvedType::ArrayU8(_)) {
            self.emit_pointer(destination);
            self.emit_pointer(source);
            self.output.push(0x41);
            write_i64(self.output, i64::from(size));
            self.output.extend([0xfc, 0x0a, 0x00, 0x00]);
            return;
        }
        let mut stores = Vec::new();
        let mut done = 0;
        while done < size {
            let (width, load, store) = match size - done {
                8.. => (8, 0x29, 0x37),
                4.. => (4, 0x28, 0x36),
                2.. => (2, 0x2f, 0x3b),
                _ => (1, 0x2d, 0x3a),
            };
            self.output.push(0x20);
            write_u32(self.output, destination.local);
            self.output.push(0x20);
            write_u32(self.output, source.local);
            self.output.extend([load, 0x00]);
            write_u32(self.output, source.offset + done);
            stores.push((store, destination.offset + done));
            done += width;
        }
        for (store, offset) in stores.into_iter().rev() {
            self.output.extend([store, 0x00]);
            write_u32(self.output, offset);
        }
    }
}
