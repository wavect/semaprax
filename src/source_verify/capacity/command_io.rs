//! Capacity flows contributed by command and network host operations.
//!
//! The mapping is keyed on the closed operation enum so a new table entry
//! must be classified here explicitly; `hir::byte_capacity` mirrors every
//! allocation-relevant arm so source and HIR summaries agree.

use std::collections::BTreeMap;

use super::source_transcript_source_from_roots;
use crate::ast::Expr;
use crate::byte_data_capacity::{CapacityFlow, TranscriptSource};
use crate::hir::ResolvedHostCommandOperation;

pub(super) fn flow(
    operation: ResolvedHostCommandOperation,
    path: &str,
    args: &[Expr],
    transcript_roots: &BTreeMap<String, TranscriptSource>,
) -> Option<CapacityFlow> {
    let site = path.to_owned();
    match operation {
        ResolvedHostCommandOperation::ProcessRun
        | ResolvedHostCommandOperation::ProcessRunChecked => Some(CapacityFlow::BytesCopy {
            site,
            operation: crate::command_io_ops::name(operation),
            conservative_payload_bytes: crate::process_ops::output_capacity(
                args.get(6).and_then(|e| {
                    if let crate::ast::ExprKind::Usize(v) = &e.kind {
                        Some(*v)
                    } else {
                        None
                    }
                }),
                args.get(7).and_then(|e| {
                    if let crate::ast::ExprKind::Usize(v) = &e.kind {
                        Some(*v)
                    } else {
                        None
                    }
                }),
            ),
        }),
        ResolvedHostCommandOperation::StdinStreamOpen => Some(CapacityFlow::StdinRead {
            site,
            conservative_payload_bytes: crate::stdin_stream_ops::CHUNK_BYTES,
        }),
        ResolvedHostCommandOperation::StdinStreamNext => None,
        ResolvedHostCommandOperation::StdinRead => Some(CapacityFlow::StdinRead {
            site,
            conservative_payload_bytes: crate::command_io_ops::MAX_INPUT_BYTES,
        }),
        ResolvedHostCommandOperation::StderrWrite => Some(CapacityFlow::StderrWrite {
            site,
            source: source_transcript_source_from_roots(args.first()?, transcript_roots),
        }),
        // `net_stream_stdout` publishes through the same runtime-bounded
        // stdout transcript as `stdout_append`.
        ResolvedHostCommandOperation::StdoutAppend
        | ResolvedHostCommandOperation::NetStreamStdout => {
            Some(CapacityFlow::StdoutAppend { site })
        }
        ResolvedHostCommandOperation::StderrAppend => Some(CapacityFlow::StderrAppend { site }),
        // One bounded network read is an owned-byte allocation site with the
        // conservative chunk payload; it is not a stdin read.
        ResolvedHostCommandOperation::NetRecv => Some(CapacityFlow::BytesCopy {
            site,
            operation: crate::command_io_ops::name(operation),
            conservative_payload_bytes: crate::network_io_ops::MAX_CHUNK_BYTES,
        }),
        ResolvedHostCommandOperation::FileRead
        | ResolvedHostCommandOperation::FileList
        | ResolvedHostCommandOperation::FileListChecked => Some(CapacityFlow::BytesCopy {
            site,
            operation: crate::command_io_ops::name(operation),
            conservative_payload_bytes: crate::filesystem_ops::MAX_FILE_BYTES,
        }),
        ResolvedHostCommandOperation::HttpsGet
        | ResolvedHostCommandOperation::HttpsPost
        | ResolvedHostCommandOperation::HttpsGetRedirect
        | ResolvedHostCommandOperation::HttpsGetPublic => Some(CapacityFlow::BytesCopy {
            site,
            operation: crate::command_io_ops::name(operation),
            conservative_payload_bytes: crate::network_io_ops::MAX_CHUNK_BYTES,
        }),
        ResolvedHostCommandOperation::HostRandomBytes
        | ResolvedHostCommandOperation::HostUuidV4 => Some(CapacityFlow::BytesCopy {
            site,
            operation: crate::command_io_ops::name(operation),
            conservative_payload_bytes: crate::random_ops::result_capacity(operation),
        }),
        ResolvedHostCommandOperation::ClockRead
        | ResolvedHostCommandOperation::EnvLen
        | ResolvedHostCommandOperation::EnvNameUtf8
        | ResolvedHostCommandOperation::EnvValueUtf8
        | ResolvedHostCommandOperation::FileWriteNew
        | ResolvedHostCommandOperation::FileStat
        | ResolvedHostCommandOperation::FileCreateDir
        | ResolvedHostCommandOperation::FileRemove
        | ResolvedHostCommandOperation::FileWriteAtomic
        | ResolvedHostCommandOperation::FileWriteAtomicChecked
        | ResolvedHostCommandOperation::ArgsLen
        | ResolvedHostCommandOperation::ArgUtf8
        | ResolvedHostCommandOperation::NetConnect
        | ResolvedHostCommandOperation::NetSend
        | ResolvedHostCommandOperation::NetWait
        | ResolvedHostCommandOperation::NetClose
        | ResolvedHostCommandOperation::NetTlsConnect
        | ResolvedHostCommandOperation::NetListen
        | ResolvedHostCommandOperation::NetAccept
        | ResolvedHostCommandOperation::NetTlsAccept
        | ResolvedHostCommandOperation::NetCloseListener => None,
    }
}

pub(super) fn source_capacity_invariant(
    function: &str,
) -> crate::byte_data_capacity::CapacityError {
    crate::byte_data_capacity::CapacityError {
        witness_help: None,
        diagnostic: crate::byte_data_capacity::CapacityDiagnostic::Invariant,
        function: Some(function.to_owned()),
        detail: "source byte-data capacity projection could not be reconstructed".to_owned(),
    }
}
