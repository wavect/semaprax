//! `semaprax certificate export-checker`: the scripts and Lean files that check a
//! receipt, as they were when this compiler was built.
//!
//! The reader of a certificate should not have to trust this binary. So the files come
//! with their digests, to compare with those of the repository, and nothing runs them.
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;

use semaprax::digest_hex::LowerHex;

/// The digests, as `shasum -a 256 -c` reads them.
const DIGESTS: &str = "SHA256SUMS";

macro_rules! embedded {
    ($($path:literal)*) => {
        &[$(($path, include_bytes!(concat!("../../../proofs/", $path)).as_slice())),*]
    };
}

/// Relative to `proofs`. `test_certificate.py` compares this list with what the
/// checker loads.
const FILES: &[(&str, &[u8])] = embedded! {
    "kernel-stack/Agreement.lean"
    "kernel-stack/Bindings.lean"
    "kernel-stack/Check.lean"
    "kernel-stack/Encoding.lean"
    "kernel-stack/Eval.lean"
    "kernel-stack/Execute.lean"
    "kernel-stack/Lower.lean"
    "kernel-stack/Module.lean"
    "kernel-stack/Render.lean"
    "kernel-stack/Source.lean"
    "kernel-stack/artifacts.py"
    "kernel-stack/codec/Closed.lean"
    "kernel-stack/codec/Entries.lean"
    "kernel-stack/codec/Envelope.lean"
    "kernel-stack/codec/Framing.lean"
    "kernel-stack/codec/Functions.lean"
    "kernel-stack/codec/Headers.lean"
    "kernel-stack/codec/Immediate.lean"
    "kernel-stack/codec/Opcode.lean"
    "kernel-stack/codec/Section.lean"
    "kernel-stack/codec/Serialize.lean"
    "kernel-stack/codec/Statements.lean"
    "kernel-stack/codec/Stream.lean"
    "kernel-stack/codec/Whole.lean"
    "kernel-stack/codec/certificate.py"
    "kernel-stack/codec/codec_replay.py"
    "kernel-stack/codec/copy_export.py"
    "kernel-stack/codec/entries.py"
    "kernel-stack/codec/floating.py"
    "kernel-stack/codec/read_only.py"
    "kernel-stack/codec/statements.py"
    "kernel-stack/core/Admission.lean"
    "kernel-stack/core/Allocate.lean"
    "kernel-stack/core/BlockRuns.lean"
    "kernel-stack/core/Blocks.lean"
    "kernel-stack/core/Budget.lean"
    "kernel-stack/core/Build.lean"
    "kernel-stack/core/Call.lean"
    "kernel-stack/core/Certified.lean"
    "kernel-stack/core/Compose.lean"
    "kernel-stack/core/Decode.lean"
    "kernel-stack/core/Depth.lean"
    "kernel-stack/core/DepthSpec.lean"
    "kernel-stack/core/Domain.lean"
    "kernel-stack/core/Export.lean"
    "kernel-stack/core/Finite.lean"
    "kernel-stack/core/Fuel.lean"
    "kernel-stack/core/Inline.lean"
    "kernel-stack/core/Joint.lean"
    "kernel-stack/core/Layout.lean"
    "kernel-stack/core/Machine.lean"
    "kernel-stack/core/Numeric.lean"
    "kernel-stack/core/Primitives.lean"
    "kernel-stack/core/Ranked.lean"
    "kernel-stack/core/Raw.lean"
    "kernel-stack/core/Relation.lean"
    "kernel-stack/core/Scope.lean"
    "kernel-stack/core/Selection.lean"
    "kernel-stack/core/Simulation.lean"
    "kernel-stack/core/Stable.lean"
    "kernel-stack/core/StableCall.lean"
    "kernel-stack/core/Table.lean"
    "kernel-stack/core/Total.lean"
    "kernel-stack/core/Wire.lean"
    "kernel-stack/core/ranks.py"
    "kernel-stack/core/trace.py"
    "kernel-stack/core/witness.py"
    "kernel-stack/float/Exports.lean"
    "kernel-stack/float/Machine.lean"
    "kernel-stack/memory/CopyExport.lean"
    "kernel-stack/memory/CopyFrame.lean"
    "kernel-stack/memory/CopyWorker.lean"
    "kernel-stack/memory/Frame.lean"
    "kernel-stack/memory/ListCell.lean"
    "kernel-stack/memory/ListExport.lean"
    "kernel-stack/memory/LiteralExport.lean"
    "kernel-stack/memory/SumExport.lean"
    "kernel-stack/memory/SumWorker.lean"
    "kernel-stack/memory/TextPool.lean"
    "kernel-stack/print/Every.lean"
    "kernel-stack/print/Follow.lean"
    "kernel-stack/print/Heard.lean"
    "kernel-stack/print/Page.lean"
    "kernel-stack/print/Say.lean"
    "kernel-stack/print/Speak.lean"
    "kernel-stack/print/replay.py"
    "kernel-stack/reify.py"
    "kernel-stack/replay.py"
    "kernel0-lean/Kernel0.lean"
    "wasm-arithmetic/Host.lean"
};

/// Write the files to the new directory `target`, and say what they are.
pub(super) fn export(target: &Path) -> std::io::Result<String> {
    let mut digests = String::new();
    for (path, content) in FILES {
        writeln!(digests, "{:x}  {path}", LowerHex(Sha256::digest(content))).unwrap();
    }
    // An existing directory is refused, so no other file is among those of the checker.
    std::fs::create_dir(target)?;
    let write = |path: &str, content: &[u8]| -> std::io::Result<()> {
        let path = target.join(path);
        std::fs::create_dir_all(path.parent().unwrap_or(target))?;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?
            .write_all(content)
    };
    for (path, content) in FILES {
        write(path, content)?;
    }
    write(DIGESTS, digests.as_bytes())?;
    Ok(format!(
        "{} files and {DIGESTS} written, {DIGESTS} has the digest {:x}\n\
         checker {}\n",
        FILES.len(),
        LowerHex(Sha256::digest(digests.as_bytes())),
        target.join("kernel-stack/codec/certificate.py").display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_are_written_once_and_with_their_digests() {
        let target = std::env::temp_dir().join(format!("spx-checker-{}", std::process::id()));
        let text = export(&target).unwrap();
        let digests = std::fs::read_to_string(target.join(DIGESTS)).unwrap();
        assert_eq!(digests.lines().count(), FILES.len());
        for line in digests.lines() {
            let (digest, path) = line.split_once("  ").unwrap();
            let content = std::fs::read(target.join(path)).unwrap();
            assert_eq!(format!("{:x}", LowerHex(Sha256::digest(&content))), digest);
        }
        assert!(text.contains("certificate.py"), "{text}");
        assert!(export(&target).is_err());
        std::fs::remove_dir_all(target).unwrap();
    }
}
