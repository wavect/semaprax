//! Successful String or Vec replacement consumes only the replay-authenticated old leaf.
use super::*;
impl NativeBytesPlan {
    pub(super) fn release_replaced_string(
        &self,
        transition: &CleanupTransition,
        destination: &ByteSlot,
    ) -> String {
        let CleanupTransition::Renew { at, .. } = transition else {
            return String::new();
        };
        let replaces = match destination.kind {
            OwnedLeafKind::String => true,
            // Every other renewed vector was given to its update already.
            OwnedLeafKind::Vec => self.replaced_vectors.contains(at),
            _ => false,
        };
        if !replaces {
            return String::new();
        }
        self.emit_finalizers(std::slice::from_ref(destination), false)
    }
}
