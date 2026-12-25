//! Target-neutral capacity authority for Portable Indexed Byte Data v1.
//!
//! This module deliberately consumes a small, identity-bearing projection
//! instead of backend storage. Source verification and hostile-HIR validation
//! can build the projection independently and must obtain the same summaries.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

pub(crate) const MAX_ARRAY_BYTES: u64 = 65_536;
pub(crate) const MAX_INLINE_ARRAY_FRAME_BYTES: u64 = 65_536;
pub(crate) const MAX_ACTIVE_ARRAY_CALL_PATH_BYTES: u64 = 65_536;
pub(crate) const MAX_BYTES_COPY_SITES: u32 = 32;
pub(crate) const MAX_OWNED_BYTE_PAYLOAD_BYTES: u64 = 2_097_152;
pub(crate) const MAX_STDOUT_TRANSCRIPT_BYTES: u64 = 65_536;
pub(crate) const MAX_STDOUT_WRITES_PER_PATH: u64 = 1;
pub(crate) const MAX_STDERR_WRITES_PER_PATH: u64 = 1;
pub(crate) const MAX_STDIN_READS_PER_PATH: u64 = 1;
pub(crate) const MAX_COMBINED_TRANSCRIPT_BYTES: u64 = 65_536;

pub(crate) const MAX_FUNCTIONS: usize = 4_096;
const MAX_FLOW_NODES: usize = 65_536;
const MAX_ARRAY_SLOTS_PER_FUNCTION: usize = 65_536;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum ArrayStorageKind {
    Parameter,
    Binding,
    Temporary,
    CallStaging,
    ProvisionalResult,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ArrayStorageSlot {
    pub identity: String,
    pub kind: ArrayStorageKind,
    pub length: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum CapacityFlow {
    Empty,
    Sequence(Vec<CapacityFlow>),
    Alternative(Vec<CapacityFlow>),
    Call {
        site: String,
        callee: String,
    },
    /// One owned byte allocation. `operation` is the authored builtin name and
    /// only names the refusal; it carries no capacity fact.
    BytesCopy {
        site: String,
        operation: &'static str,
        conservative_payload_bytes: u64,
    },
    StdinRead {
        site: String,
        conservative_payload_bytes: u64,
    },
    StdoutWrite {
        site: String,
        source: TranscriptSource,
    },
    StderrWrite {
        site: String,
        source: TranscriptSource,
    },
    /// Runtime-bounded transcript publication. Unlike the legacy write
    /// operations, an append may execute repeatedly, also through a call from a
    /// loop body and in a call cycle; the command runtime owns
    /// the exact cumulative `MAX_COMBINED_TRANSCRIPT_BYTES` check.
    StdoutAppend {
        site: String,
    },
    StderrAppend {
        site: String,
    },
    Loop {
        condition: Box<CapacityFlow>,
        body: Box<CapacityFlow>,
    },
    /// Supplied only by independent source/HIR owned-iterator provenance.
    FiniteOwnedLoop {
        iterations: u32,
        condition: Box<CapacityFlow>,
        body: Box<CapacityFlow>,
    },
    /// One fused construction loop under the explicit
    /// [`AllocationStrategy::FusedConstructionV1`]. It charges exactly one
    /// backing event and `rows * width` payload bytes; `producer` names the
    /// body's single `BytesCopy` site. The flow records a selection. It does
    /// not prove count, destination, fresh row or escape facts.
    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "constructed only by the pending source/HIR fused selectors"
        )
    )]
    FusedConstruction {
        producer: String,
        rows: u32,
        width: u64,
        condition: Box<CapacityFlow>,
        body: Box<CapacityFlow>,
    },
}

/// Explicit, versioned allocation strategy selected by the analyzing entry.
/// [`analyze`] always uses `Legacy`; no flow, cache or graph fact selects one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AllocationStrategy {
    Legacy,
    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "selected only by the pending source/HIR fused entries"
        )
    )]
    FusedConstructionV1,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum TranscriptSource {
    Fixed(u64),
    CommandArguments,
    Stdin,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct FunctionCapacityInput {
    pub function: String,
    pub array_slots: Vec<ArrayStorageSlot>,
    pub execution: CapacityFlow,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct FunctionCapacitySummary {
    pub inline_array_frame_bytes: u64,
    pub active_array_call_path_bytes: u64,
    pub bytes_copy_sites: u32,
    pub owned_byte_payload_bytes: u64,
    pub stdin_read_sites: u64,
    pub stdout_write_sites: u64,
    pub stderr_write_sites: u64,
    pub stdout_append_sites: u64,
    pub stderr_append_sites: u64,
    pub transcript_bytes: u64,
    /// Fused backing events already included in `bytes_copy_sites`.
    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "read by the pending fused refusal and executor lanes"
        )
    )]
    pub fused_backing_events: u32,
    transcript_paths: Vec<TranscriptPath>,
}

impl Default for FunctionCapacitySummary {
    fn default() -> Self {
        Self {
            inline_array_frame_bytes: 0,
            active_array_call_path_bytes: 0,
            bytes_copy_sites: 0,
            fused_backing_events: 0,
            owned_byte_payload_bytes: 0,
            stdin_read_sites: 0,
            stdout_write_sites: 0,
            stderr_write_sites: 0,
            stdout_append_sites: 0,
            stderr_append_sites: 0,
            transcript_bytes: 0,
            transcript_paths: vec![TranscriptPath::default()],
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ProgramCapacitySummary {
    strategy: AllocationStrategy,
    functions: BTreeMap<String, FunctionCapacitySummary>,
}

impl ProgramCapacitySummary {
    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "read by the pending fused refusal and executor lanes"
        )
    )]
    pub(crate) fn strategy(&self) -> AllocationStrategy {
        self.strategy
    }

    pub(crate) fn function(&self, identity: &str) -> Option<&FunctionCapacitySummary> {
        self.functions.get(identity)
    }

    pub(crate) fn functions(
        &self,
    ) -> impl ExactSizeIterator<Item = (&str, &FunctionCapacitySummary)> {
        self.functions
            .iter()
            .map(|(identity, summary)| (identity.as_str(), summary))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CapacityDiagnostic {
    Array,
    Allocation,
    Transcript,
    Invariant,
}

impl CapacityDiagnostic {
    pub(crate) const fn code(self) -> &'static str {
        match self {
            Self::Array => "SPX-T261",
            Self::Allocation => "SPX-T267",
            Self::Transcript => "SPX-T269",
            Self::Invariant => "SPX-H006",
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct CapacityError {
    pub diagnostic: CapacityDiagnostic,
    pub function: Option<String>,
    pub detail: String,
    pub witness_help: Option<String>,
}

impl Clone for CapacityError {
    fn clone(&self) -> Self {
        Self {
            diagnostic: self.diagnostic,
            function: self.function.clone(),
            detail: self.detail.clone(),
            // The original primary clones stay unchanged. Optional new owned
            // help is acquired only through its independently paid constructor.
            witness_help: self.witness_help.as_deref().and_then(witnesses::clone_help),
        }
    }
}

impl fmt::Display for CapacityError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(function) = &self.function {
            write!(
                formatter,
                "{} in `{function}`: {}",
                self.diagnostic.code(),
                self.detail
            )
        } else {
            write!(formatter, "{}: {}", self.diagnostic.code(), self.detail)
        }
    }
}

impl std::error::Error for CapacityError {}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct AllocationSummary {
    sites: u32,
    stdin_sites: u64,
    payload_bytes: u64,
    fused: u32,
}

#[derive(Clone, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
struct TranscriptPath {
    stdout_sites: u64,
    stderr_sites: u64,
    stdout_append_sites: u64,
    stderr_append_sites: u64,
    sources: Vec<TranscriptSource>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct TranscriptSummary {
    paths: Vec<TranscriptPath>,
}

impl Default for TranscriptSummary {
    fn default() -> Self {
        Self {
            paths: vec![TranscriptPath::default()],
        }
    }
}

#[derive(Clone, Copy)]
enum FoldMode {
    Array,
    Allocation,
    Transcript,
}

struct ValidatedFunction<'a> {
    input: &'a FunctionCapacityInput,
    frame_bytes: u64,
    callees: BTreeSet<&'a str>,
    has_local_copy: bool,
    has_local_stdin_read: bool,
    output: LocalOutput,
}

/// The output operations a function executes itself.
#[derive(Clone, Copy, Default)]
struct LocalOutput {
    /// `stdout_write` or `stderr_write`, which one path executes once.
    write: bool,
    stdout_append: bool,
    stderr_append: bool,
}

impl LocalOutput {
    fn any(self) -> bool {
        self.write || self.stdout_append || self.stderr_append
    }
}

/// The unchanged default: `Legacy`, under which a fused flow is an invariant.
pub(crate) fn analyze(
    functions: &[FunctionCapacityInput],
) -> Result<ProgramCapacitySummary, CapacityError> {
    analyze_with_strategy(functions, AllocationStrategy::Legacy)
}

/// Selected analysis entry. A non-`Legacy` strategy only admits its own flow
/// node. Every existing per-path and per-value limit still applies.
pub(crate) fn analyze_with_strategy(
    functions: &[FunctionCapacityInput],
    strategy: AllocationStrategy,
) -> Result<ProgramCapacitySummary, CapacityError> {
    if functions.len() > MAX_FUNCTIONS {
        return Err(invariant(
            None,
            "byte-data capacity function count exceeds the compiler bound",
        ));
    }
    let mut by_id = BTreeMap::<&str, &FunctionCapacityInput>::new();
    for function in functions {
        require_identity(&function.function, None, "function")?;
        if by_id.insert(&function.function, function).is_some() {
            return Err(invariant(
                Some(&function.function),
                "duplicate function identity in byte-data capacity input",
            ));
        }
    }

    let mut validated = BTreeMap::<&str, ValidatedFunction<'_>>::new();
    for (identity, function) in &by_id {
        let frame_bytes = validate_slots(function)?;
        let (callees, has_local_copy, has_local_stdin_read, output) =
            validate_flow(function, &by_id, strategy)?;
        validated.insert(
            identity,
            ValidatedFunction {
                input: function,
                frame_bytes,
                callees,
                has_local_copy,
                has_local_stdin_read,
                output,
            },
        );
    }

    let array_relevant = reverse_reachable(&validated, |item| item.frame_bytes != 0);
    let allocation_relevant = reverse_reachable(&validated, |item| {
        item.has_local_copy || item.has_local_stdin_read
    });
    let transcript_relevant = reverse_reachable(&validated, |item| item.output.any());
    let array_order =
        relevant_topological_order(&validated, &array_relevant, CapacityDiagnostic::Array)?;
    let allocation_order = relevant_topological_order(
        &validated,
        &allocation_relevant,
        CapacityDiagnostic::Allocation,
    )?;
    let appended = appended_only(&validated, &transcript_relevant);
    let repeated = reaches_a_cycle(&validated, &appended);
    let bounded = transcript_relevant
        .difference(&repeated)
        .copied()
        .collect::<BTreeSet<_>>();
    let transcript_order =
        relevant_topological_order(&validated, &bounded, CapacityDiagnostic::Transcript)?;

    let mut summaries = validated
        .iter()
        .map(|(identity, item)| {
            (
                (*identity).to_owned(),
                FunctionCapacitySummary {
                    inline_array_frame_bytes: item.frame_bytes,
                    ..FunctionCapacitySummary::default()
                },
            )
        })
        .collect::<BTreeMap<_, _>>();

    for identity in array_order.into_iter().rev() {
        let item = &validated[identity];
        let child_bytes = fold_flow(
            &item.input.execution,
            FoldMode::Array,
            identity,
            &summaries,
            &by_id,
        )?
        .0;
        let active = item.frame_bytes.checked_add(child_bytes).ok_or_else(|| {
            array_error(
                identity,
                "active array call-path byte calculation overflowed",
            )
        })?;
        if active > MAX_ACTIVE_ARRAY_CALL_PATH_BYTES {
            return Err(array_error(
                identity,
                format!(
                    "active array call-path uses {active} bytes; limit is {MAX_ACTIVE_ARRAY_CALL_PATH_BYTES}"
                ),
            ));
        }
        summaries
            .get_mut(identity)
            .expect("validated function has a summary")
            .active_array_call_path_bytes = active;
    }

    for identity in allocation_order.into_iter().rev() {
        let item = &validated[identity];
        let (_, allocation, _) = fold_flow(
            &item.input.execution,
            FoldMode::Allocation,
            identity,
            &summaries,
            &by_id,
        )?;
        if allocation.sites > MAX_BYTES_COPY_SITES {
            return Err(allocation_error(
                identity,
                format!(
                    "{} path reaches {} sites; limit is {MAX_BYTES_COPY_SITES}",
                    operations::named(&item.input.execution, &by_id),
                    allocation.sites
                ),
            ));
        }
        if allocation.stdin_sites > MAX_STDIN_READS_PER_PATH {
            return Err(allocation_error(
                identity,
                format!(
                    "stdin_read path reaches {} sites; limit is {MAX_STDIN_READS_PER_PATH}",
                    allocation.stdin_sites
                ),
            ));
        }
        if allocation.payload_bytes > MAX_OWNED_BYTE_PAYLOAD_BYTES {
            return Err(allocation_error(
                identity,
                format!(
                    "{} path admits {} payload bytes; limit is {MAX_OWNED_BYTE_PAYLOAD_BYTES}",
                    operations::named(&item.input.execution, &by_id),
                    allocation.payload_bytes
                ),
            ));
        }
        let summary = summaries
            .get_mut(identity)
            .expect("validated function has a summary");
        summary.bytes_copy_sites = allocation.sites;
        summary.stdin_read_sites = allocation.stdin_sites;
        summary.owned_byte_payload_bytes = allocation.payload_bytes;
        summary.fused_backing_events = allocation.fused;
    }

    // Callees first. A function that only appends never calls one that writes,
    // so the repeated ones fold between the two groups.
    let (before, after): (Vec<_>, Vec<_>) = transcript_order
        .into_iter()
        .rev()
        .partition(|identity| !repeated.is_empty() && appended.contains(identity));
    for identity in before {
        let summary = fold_transcript(identity, &validated[identity], &summaries, &by_id)?;
        summaries.insert(identity.to_owned(), summary);
    }
    if !repeated.is_empty() {
        // The runtime budget bounds the appends of a call cycle, so no static
        // count exists or is needed: a call into `repeated` counts as one
        // append on each channel it can reach.
        let stdout = reverse_reachable(&validated, |item| item.output.stdout_append);
        let stderr = reverse_reachable(&validated, |item| item.output.stderr_append);
        for identity in &repeated {
            summaries
                .get_mut(*identity)
                .expect("validated function has a summary")
                .transcript_paths = vec![TranscriptPath {
                stdout_append_sites: u64::from(stdout.contains(identity)),
                stderr_append_sites: u64::from(stderr.contains(identity)),
                ..TranscriptPath::default()
            }];
        }
        let folded = repeated
            .iter()
            .map(|identity| {
                fold_transcript(identity, &validated[identity], &summaries, &by_id)
                    .map(|summary| ((*identity).to_owned(), summary))
            })
            .collect::<Result<Vec<_>, _>>()?;
        summaries.extend(folded);
    }
    for identity in after {
        let summary = fold_transcript(identity, &validated[identity], &summaries, &by_id)?;
        summaries.insert(identity.to_owned(), summary);
    }

    Ok(ProgramCapacitySummary {
        strategy,
        functions: summaries,
    })
}

/// The summary of `identity` with its transcript, from the summaries of its
/// callees.
fn fold_transcript(
    identity: &str,
    item: &ValidatedFunction<'_>,
    summaries: &BTreeMap<String, FunctionCapacitySummary>,
    by_id: &BTreeMap<&str, &FunctionCapacityInput>,
) -> Result<FunctionCapacitySummary, CapacityError> {
    let (_, _, transcript) = fold_flow(
        &item.input.execution,
        FoldMode::Transcript,
        identity,
        summaries,
        by_id,
    )?;
    let mut stdout_sites = 0;
    let mut stderr_sites = 0;
    let mut stdout_append_sites = 0;
    let mut stderr_append_sites = 0;
    let mut transcript_bytes = 0;
    for path in &transcript.paths {
        if path.stdout_sites > MAX_STDOUT_WRITES_PER_PATH {
            let mut selected = transcript_error(
                identity,
                format!(
                    "stdout_write path reaches {} sites; limit is {}",
                    path.stdout_sites, MAX_STDOUT_WRITES_PER_PATH
                ),
            );
            selected.witness_help = witnesses::repeated(
                &item.input.execution,
                identity,
                by_id,
                witnesses::Query::Stdout,
            );
            return Err(selected);
        }
        if path.stderr_sites > MAX_STDERR_WRITES_PER_PATH {
            let mut selected = transcript_error(
                identity,
                format!(
                    "stderr_write path reaches {} sites; limit is {}",
                    path.stderr_sites, MAX_STDERR_WRITES_PER_PATH
                ),
            );
            selected.witness_help = witnesses::repeated(
                &item.input.execution,
                identity,
                by_id,
                witnesses::Query::Stderr,
            );
            return Err(selected);
        }
        stdout_sites = stdout_sites.max(path.stdout_sites);
        stderr_sites = stderr_sites.max(path.stderr_sites);
        stdout_append_sites = stdout_append_sites.max(path.stdout_append_sites);
        stderr_append_sites = stderr_append_sites.max(path.stderr_append_sites);
        transcript_bytes = transcript_bytes.max(transcript_path_bytes(identity, path)?);
    }
    let mut summary = summaries[identity].clone();
    summary.stdout_write_sites = stdout_sites;
    summary.stderr_write_sites = stderr_sites;
    summary.stdout_append_sites = stdout_append_sites;
    summary.stderr_append_sites = stderr_append_sites;
    summary.transcript_bytes = transcript_bytes;
    summary.transcript_paths = transcript.paths;
    Ok(summary)
}

/// The functions of `relevant` that reach an append and no `stdout_write` or
/// `stderr_write`.
fn appended_only<'a>(
    functions: &BTreeMap<&'a str, ValidatedFunction<'a>>,
    relevant: &BTreeSet<&'a str>,
) -> BTreeSet<&'a str> {
    let written = reverse_reachable(functions, |item| item.output.write);
    relevant.difference(&written).copied().collect()
}

/// The functions of `selected` on a call cycle or calling into one. `selected`
/// holds every callee that matters.
fn reaches_a_cycle<'a>(
    functions: &BTreeMap<&'a str, ValidatedFunction<'a>>,
    selected: &BTreeSet<&'a str>,
) -> BTreeSet<&'a str> {
    let mut open = BTreeMap::new();
    let mut callers = BTreeMap::<&str, Vec<&'a str>>::new();
    for identity in selected {
        let callees = functions[identity].callees.intersection(selected);
        let mut count = 0usize;
        for callee in callees {
            callers.entry(*callee).or_default().push(*identity);
            count += 1;
        }
        open.insert(*identity, count);
    }
    let mut ready = open
        .iter()
        .filter_map(|(identity, count)| (*count == 0).then_some(*identity))
        .collect::<Vec<_>>();
    while let Some(identity) = ready.pop() {
        for caller in callers.remove(identity).unwrap_or_default() {
            let count = open.get_mut(caller).expect("a selected caller is counted");
            *count -= 1;
            if *count == 0 {
                ready.push(caller);
            }
        }
    }
    open.into_iter()
        .filter_map(|(identity, count)| (count != 0).then_some(identity))
        .collect()
}

fn validate_slots(function: &FunctionCapacityInput) -> Result<u64, CapacityError> {
    if function.array_slots.len() > MAX_ARRAY_SLOTS_PER_FUNCTION {
        return Err(array_error(
            &function.function,
            "inline array slot count exceeds the compiler bound",
        ));
    }
    let mut identities = BTreeSet::new();
    let mut total = 0u64;
    for slot in &function.array_slots {
        require_identity(
            &slot.identity,
            Some(&function.function),
            "array storage slot",
        )?;
        if !identities.insert(slot.identity.as_str()) {
            return Err(invariant(
                Some(&function.function),
                format!("duplicate array storage slot `{}`", slot.identity),
            ));
        }
        let length = u64::from(slot.length);
        if length > MAX_ARRAY_BYTES {
            return Err(array_error(
                &function.function,
                format!(
                    "array storage slot `{}` has length {length}; limit is {MAX_ARRAY_BYTES}",
                    slot.identity
                ),
            ));
        }
        total = total.checked_add(length).ok_or_else(|| {
            array_error(
                &function.function,
                "inline array frame byte calculation overflowed",
            )
        })?;
    }
    if total > MAX_INLINE_ARRAY_FRAME_BYTES {
        return Err(array_error(
            &function.function,
            format!(
                "inline array frame uses {total} bytes; limit is {MAX_INLINE_ARRAY_FRAME_BYTES}"
            ),
        ));
    }
    Ok(total)
}

fn validate_flow<'a>(
    function: &'a FunctionCapacityInput,
    functions: &BTreeMap<&str, &FunctionCapacityInput>,
    strategy: AllocationStrategy,
) -> Result<(BTreeSet<&'a str>, bool, bool, LocalOutput), CapacityError> {
    let mut pending = vec![&function.execution];
    let mut nodes = 0usize;
    let mut callees = BTreeSet::new();
    let mut sites = BTreeSet::new();
    let mut has_local_copy = false;
    let mut has_local_stdin_read = false;
    let mut output = LocalOutput::default();
    while let Some(flow) = pending.pop() {
        nodes = nodes.checked_add(1).ok_or_else(|| {
            invariant(
                Some(&function.function),
                "capacity flow node count overflowed",
            )
        })?;
        if nodes > MAX_FLOW_NODES {
            return Err(flow_node_bound(&function.function));
        }
        match flow {
            CapacityFlow::Empty => {}
            CapacityFlow::Sequence(children) | CapacityFlow::Alternative(children) => {
                pending.extend(children.iter().rev());
            }
            CapacityFlow::Call { site, callee } => {
                require_identity(site, Some(&function.function), "call site")?;
                require_identity(callee, Some(&function.function), "callee")?;
                if !sites.insert(site.as_str()) {
                    return Err(invariant(
                        Some(&function.function),
                        format!("duplicate capacity site `{site}`"),
                    ));
                }
                if !functions.contains_key(callee.as_str()) {
                    return Err(invariant(
                        Some(&function.function),
                        format!("unknown capacity callee `{callee}`"),
                    ));
                }
                callees.insert(callee.as_str());
            }
            CapacityFlow::BytesCopy {
                site,
                operation,
                conservative_payload_bytes,
            } => {
                require_identity(site, Some(&function.function), "bytes_copy site")?;
                if !sites.insert(site.as_str()) {
                    return Err(invariant(
                        Some(&function.function),
                        format!("duplicate capacity site `{site}`"),
                    ));
                }
                if *conservative_payload_bytes > crate::byte_ops::MAX_OWNED_BYTE_VALUE_BYTES {
                    return Err(allocation_error(
                        &function.function,
                        format!(
                            "{operation} site `{site}` admits {conservative_payload_bytes} bytes; per-value limit is {}",
                            crate::byte_ops::MAX_OWNED_BYTE_VALUE_BYTES,
                        ),
                    ));
                }
                has_local_copy = true;
            }
            CapacityFlow::StdinRead {
                site,
                conservative_payload_bytes,
            } => {
                require_identity(site, Some(&function.function), "stdin_read site")?;
                if !sites.insert(site.as_str()) {
                    return Err(invariant(
                        Some(&function.function),
                        format!("duplicate capacity site `{site}`"),
                    ));
                }
                if *conservative_payload_bytes > crate::byte_ops::MAX_OWNED_BYTE_VALUE_BYTES {
                    return Err(allocation_error(
                        &function.function,
                        format!(
                            "stdin_read site `{site}` admits {conservative_payload_bytes} bytes; per-value limit is {}",
                            crate::byte_ops::MAX_OWNED_BYTE_VALUE_BYTES,
                        ),
                    ));
                }
                has_local_stdin_read = true;
            }
            CapacityFlow::StdoutWrite { site, .. } => {
                require_identity(site, Some(&function.function), "stdout_write site")?;
                if !sites.insert(site.as_str()) {
                    return Err(invariant(
                        Some(&function.function),
                        format!("duplicate capacity site `{site}`"),
                    ));
                }
                output.write = true;
            }
            CapacityFlow::StderrWrite { site, .. } => {
                require_identity(site, Some(&function.function), "stderr_write site")?;
                if !sites.insert(site.as_str()) {
                    return Err(invariant(
                        Some(&function.function),
                        format!("duplicate capacity site `{site}`"),
                    ));
                }
                output.write = true;
            }
            CapacityFlow::StdoutAppend { site } => {
                require_identity(site, Some(&function.function), "stdout_append site")?;
                if !sites.insert(site.as_str()) {
                    return Err(invariant(
                        Some(&function.function),
                        format!("duplicate capacity site `{site}`"),
                    ));
                }
                output.stdout_append = true;
            }
            CapacityFlow::StderrAppend { site } => {
                require_identity(site, Some(&function.function), "stderr_append site")?;
                if !sites.insert(site.as_str()) {
                    return Err(invariant(
                        Some(&function.function),
                        format!("duplicate capacity site `{site}`"),
                    ));
                }
                output.stderr_append = true;
            }
            CapacityFlow::FiniteOwnedLoop {
                iterations,
                condition,
                body,
            } => {
                if *iterations > MAX_BYTES_COPY_SITES {
                    return Err(invariant(
                        Some(&function.function),
                        "finite iterator bound exceeds the closed profile",
                    ));
                }
                pending.push(body);
                pending.push(condition);
            }
            CapacityFlow::FusedConstruction {
                producer,
                rows,
                width,
                condition,
                body,
            } => {
                fused::validate(
                    &function.function,
                    strategy,
                    producer,
                    *rows,
                    *width,
                    body,
                    nodes,
                )?;
                pending.push(body);
                pending.push(condition);
            }
            CapacityFlow::Loop { condition, body } => {
                pending.push(body);
                pending.push(condition);
            }
        }
    }
    Ok((callees, has_local_copy, has_local_stdin_read, output))
}

fn reverse_reachable<'a>(
    functions: &BTreeMap<&'a str, ValidatedFunction<'a>>,
    seed: impl Fn(&ValidatedFunction<'a>) -> bool,
) -> BTreeSet<&'a str> {
    let mut relevant = functions
        .iter()
        .filter_map(|(identity, item)| seed(item).then_some(*identity))
        .collect::<BTreeSet<_>>();
    loop {
        let before = relevant.len();
        for (identity, item) in functions {
            if item.callees.iter().any(|callee| relevant.contains(callee)) {
                relevant.insert(*identity);
            }
        }
        if relevant.len() == before {
            return relevant;
        }
    }
}

fn relevant_topological_order<'a>(
    functions: &BTreeMap<&'a str, ValidatedFunction<'a>>,
    relevant: &BTreeSet<&'a str>,
    diagnostic: CapacityDiagnostic,
) -> Result<Vec<&'a str>, CapacityError> {
    let mut indegree = relevant
        .iter()
        .map(|identity| (*identity, 0usize))
        .collect::<BTreeMap<_, _>>();
    for identity in relevant {
        for callee in &functions[identity].callees {
            if relevant.contains(callee) {
                let degree = indegree
                    .get_mut(callee)
                    .expect("relevant callee has indegree");
                *degree = degree.checked_add(1).ok_or_else(|| {
                    invariant(Some(identity), "capacity graph indegree overflowed")
                })?;
            }
        }
    }
    let mut ready = indegree
        .iter()
        .filter_map(|(identity, degree)| (*degree == 0).then_some(*identity))
        .collect::<BTreeSet<_>>();
    let mut order = Vec::with_capacity(relevant.len());
    while let Some(identity) = ready.pop_first() {
        order.push(identity);
        for callee in &functions[identity].callees {
            if !relevant.contains(callee) {
                continue;
            }
            let degree = indegree
                .get_mut(callee)
                .expect("relevant callee has indegree");
            *degree -= 1;
            if *degree == 0 {
                ready.insert(callee);
            }
        }
    }
    if order.len() != relevant.len() {
        let identity = indegree
            .iter()
            .find_map(|(identity, degree)| (*degree != 0).then_some(*identity))
            .expect("incomplete topological order has a cycle member");
        let detail = match diagnostic {
            CapacityDiagnostic::Array => {
                "call-graph cycle can reach nonzero inline array storage".to_owned()
            }
            CapacityDiagnostic::Allocation => {
                let inputs = functions
                    .iter()
                    .map(|(identity, item)| (*identity, item.input))
                    .collect();
                format!(
                    "{} executable closure is cyclic",
                    operations::named(&functions[identity].input.execution, &inputs)
                )
            }
            CapacityDiagnostic::Transcript => {
                "transcript-write executable closure is cyclic".to_owned()
            }
            CapacityDiagnostic::Invariant => unreachable!(),
        };
        return Err(CapacityError {
            diagnostic,
            function: Some(identity.to_owned()),
            detail,
            witness_help: (diagnostic == CapacityDiagnostic::Transcript)
                .then(|| witnesses::cycle(functions, &indegree, identity))
                .flatten(),
        });
    }
    Ok(order)
}

fn fold_flow(
    flow: &CapacityFlow,
    mode: FoldMode,
    function: &str,
    summaries: &BTreeMap<String, FunctionCapacitySummary>,
    inputs: &BTreeMap<&str, &FunctionCapacityInput>,
) -> Result<(u64, AllocationSummary, TranscriptSummary), CapacityError> {
    enum Frame<'a> {
        Enter(&'a CapacityFlow),
        Finish(&'a CapacityFlow, usize),
    }
    let mut frames = vec![Frame::Enter(flow)];
    let mut values = Vec::<(u64, AllocationSummary, TranscriptSummary)>::new();
    while let Some(frame) = frames.pop() {
        match frame {
            Frame::Enter(node) => match node {
                CapacityFlow::Empty => values.push((
                    0,
                    AllocationSummary::default(),
                    TranscriptSummary::default(),
                )),
                CapacityFlow::Call { callee, .. } => {
                    let summary = &summaries[callee];
                    values.push((
                        summary.active_array_call_path_bytes,
                        AllocationSummary {
                            sites: summary.bytes_copy_sites,
                            stdin_sites: summary.stdin_read_sites,
                            payload_bytes: summary.owned_byte_payload_bytes,
                            fused: summary.fused_backing_events,
                        },
                        TranscriptSummary {
                            paths: summary.transcript_paths.clone(),
                        },
                    ));
                }
                CapacityFlow::BytesCopy {
                    conservative_payload_bytes,
                    ..
                } => values.push((
                    0,
                    AllocationSummary {
                        sites: 1,
                        stdin_sites: 0,
                        payload_bytes: *conservative_payload_bytes,
                        fused: 0,
                    },
                    TranscriptSummary::default(),
                )),
                CapacityFlow::StdinRead {
                    conservative_payload_bytes,
                    ..
                } => values.push((
                    0,
                    AllocationSummary {
                        sites: 0,
                        stdin_sites: 1,
                        payload_bytes: *conservative_payload_bytes,
                        fused: 0,
                    },
                    TranscriptSummary::default(),
                )),
                CapacityFlow::StdoutWrite { source, .. } => {
                    values.push((
                        0,
                        AllocationSummary::default(),
                        TranscriptSummary {
                            paths: vec![TranscriptPath {
                                stdout_sites: 1,
                                stderr_sites: 0,
                                stdout_append_sites: 0,
                                stderr_append_sites: 0,
                                sources: vec![*source],
                            }],
                        },
                    ));
                }
                CapacityFlow::StderrWrite { source, .. } => {
                    values.push((
                        0,
                        AllocationSummary::default(),
                        TranscriptSummary {
                            paths: vec![TranscriptPath {
                                stdout_sites: 0,
                                stderr_sites: 1,
                                stdout_append_sites: 0,
                                stderr_append_sites: 0,
                                sources: vec![*source],
                            }],
                        },
                    ));
                }
                CapacityFlow::StdoutAppend { .. } => values.push((
                    0,
                    AllocationSummary::default(),
                    TranscriptSummary {
                        paths: vec![TranscriptPath {
                            stdout_sites: 0,
                            stderr_sites: 0,
                            stdout_append_sites: 1,
                            stderr_append_sites: 0,
                            sources: Vec::new(),
                        }],
                    },
                )),
                CapacityFlow::StderrAppend { .. } => values.push((
                    0,
                    AllocationSummary::default(),
                    TranscriptSummary {
                        paths: vec![TranscriptPath {
                            stdout_sites: 0,
                            stderr_sites: 0,
                            stdout_append_sites: 0,
                            stderr_append_sites: 1,
                            sources: Vec::new(),
                        }],
                    },
                )),
                CapacityFlow::Sequence(children) | CapacityFlow::Alternative(children) => {
                    frames.push(Frame::Finish(node, children.len()));
                    frames.extend(children.iter().rev().map(Frame::Enter));
                }
                CapacityFlow::Loop { condition, body }
                | CapacityFlow::FiniteOwnedLoop {
                    condition, body, ..
                }
                | CapacityFlow::FusedConstruction {
                    condition, body, ..
                } => {
                    frames.push(Frame::Finish(node, 2));
                    frames.push(Frame::Enter(body));
                    frames.push(Frame::Enter(condition));
                }
            },
            Frame::Finish(node, child_count) => {
                let split = values.len().checked_sub(child_count).ok_or_else(|| {
                    invariant(Some(function), "capacity fold result stack underflowed")
                })?;
                let children = values.drain(split..).collect::<Vec<_>>();
                let alternative = matches!(node, CapacityFlow::Alternative(_));
                let mut array_bytes = 0u64;
                let mut allocation = AllocationSummary::default();
                let transcript = if alternative {
                    alternative_transcripts(function, &children)?
                } else {
                    sequence_transcripts(function, &children)?
                };
                for (child_array, child_allocation, _) in &children {
                    if alternative {
                        array_bytes = array_bytes.max(*child_array);
                        allocation.sites = allocation.sites.max(child_allocation.sites);
                        allocation.payload_bytes =
                            allocation.payload_bytes.max(child_allocation.payload_bytes);
                        allocation.stdin_sites =
                            allocation.stdin_sites.max(child_allocation.stdin_sites);
                        allocation.fused = allocation.fused.max(child_allocation.fused);
                    } else {
                        array_bytes = array_bytes.checked_add(*child_array).ok_or_else(|| {
                            array_error(function, "active array call-path calculation overflowed")
                        })?;
                        allocation.sites = allocation
                            .sites
                            .checked_add(child_allocation.sites)
                            .ok_or_else(|| {
                                allocation_error(function, "bytes_copy site count overflowed")
                            })?;
                        allocation.payload_bytes = allocation
                            .payload_bytes
                            .checked_add(child_allocation.payload_bytes)
                            .ok_or_else(|| {
                                allocation_error(function, "owned byte payload sum overflowed")
                            })?;
                        allocation.stdin_sites = allocation
                            .stdin_sites
                            .checked_add(child_allocation.stdin_sites)
                            .ok_or_else(|| {
                                allocation_error(function, "stdin_read site count overflowed")
                            })?;
                        allocation.fused = allocation
                            .fused
                            .checked_add(child_allocation.fused)
                            .ok_or_else(|| {
                                allocation_error(function, "fused backing event count overflowed")
                            })?;
                    }
                }
                if let CapacityFlow::FusedConstruction { rows, width, .. } = node {
                    // Callee allocation summaries exist only during this fold.
                    if matches!(mode, FoldMode::Allocation) {
                        allocation =
                            fused::charge(function, *rows, *width, &children[0].1, &children[1].1)?;
                    }
                }
                if let CapacityFlow::FiniteOwnedLoop { iterations, .. } = node {
                    let condition = children[0].1;
                    let body = children[1].1;
                    if condition.fused != 0 || body.fused != 0 {
                        return Err(invariant(
                            Some(function),
                            "fused construction cannot repeat inside a finite iterator",
                        ));
                    }
                    if condition.sites != 0 || condition.stdin_sites != 0 || body.stdin_sites != 0 {
                        return Err(allocation_error(function, "finite iterator allocation is outside the iteration-local scratch domain"));
                    }
                    allocation.sites = body.sites.checked_mul(*iterations).ok_or_else(|| {
                        allocation_error(function, "finite iterator allocation count overflowed")
                    })?;
                    allocation.payload_bytes = body
                        .payload_bytes
                        .checked_mul(u64::from(*iterations))
                        .ok_or_else(|| {
                            allocation_error(function, "finite iterator payload sum overflowed")
                        })?;
                    allocation.stdin_sites = 0;
                }
                if matches!(mode, FoldMode::Allocation)
                    && matches!(node, CapacityFlow::Loop { .. })
                    && (allocation.sites != 0 || allocation.stdin_sites != 0)
                {
                    return Err(allocation_error(
                        function,
                        format!(
                            "{} is reachable from a while condition or body",
                            operations::named(node, inputs)
                        ),
                    ));
                }
                if matches!(mode, FoldMode::Transcript)
                    && matches!(
                        node,
                        CapacityFlow::Loop { .. }
                            | CapacityFlow::FiniteOwnedLoop { .. }
                            | CapacityFlow::FusedConstruction { .. }
                    )
                {
                    let condition = &children[0].2;
                    let body = &children[1].2;
                    if condition.paths.iter().any(TranscriptPath::has_output) {
                        let mut selected = transcript_error(
                            function,
                            "transcript output is reachable from a while condition",
                        );
                        let component = match node {
                            CapacityFlow::Loop { condition, .. }
                            | CapacityFlow::FiniteOwnedLoop { condition, .. }
                            | CapacityFlow::FusedConstruction { condition, .. } => {
                                condition.as_ref()
                            }
                            _ => unreachable!(),
                        };
                        selected.witness_help =
                            witnesses::loop_output(component, function, inputs, "condition");
                        return Err(selected);
                    }
                    if body
                        .paths
                        .iter()
                        .any(|path| path.stdout_sites != 0 || path.stderr_sites != 0)
                    {
                        let mut selected = transcript_error(
                            function,
                            "a while body may contain only runtime-bounded append output",
                        );
                        let component = match node {
                            CapacityFlow::Loop { body, .. }
                            | CapacityFlow::FiniteOwnedLoop { body, .. }
                            | CapacityFlow::FusedConstruction { body, .. } => body.as_ref(),
                            _ => unreachable!(),
                        };
                        selected.witness_help =
                            witnesses::loop_output(component, function, inputs, "body");
                        return Err(selected);
                    }
                }
                values.push((array_bytes, allocation, transcript));
            }
        }
    }
    if values.len() != 1 {
        return Err(invariant(
            Some(function),
            "capacity fold did not produce exactly one result",
        ));
    }
    Ok(values.pop().expect("capacity fold result count checked"))
}

fn alternative_transcripts(
    function: &str,
    children: &[(u64, AllocationSummary, TranscriptSummary)],
) -> Result<TranscriptSummary, CapacityError> {
    if children.is_empty() {
        return Ok(TranscriptSummary::default());
    }
    let mut paths = BTreeSet::new();
    for (_, _, transcript) in children {
        paths.extend(transcript.paths.iter().cloned());
        if paths.len() > MAX_FLOW_NODES {
            return Err(invariant(
                Some(function),
                "transcript alternative path set exceeds the compiler bound",
            ));
        }
    }
    Ok(TranscriptSummary {
        paths: paths.into_iter().collect(),
    })
}

fn sequence_transcripts(
    function: &str,
    children: &[(u64, AllocationSummary, TranscriptSummary)],
) -> Result<TranscriptSummary, CapacityError> {
    let mut paths = vec![TranscriptPath::default()];
    for (_, _, transcript) in children {
        let product = paths
            .len()
            .checked_mul(transcript.paths.len())
            .ok_or_else(|| invariant(Some(function), "transcript path product overflowed"))?;
        if product > MAX_FLOW_NODES {
            return Err(invariant(
                Some(function),
                "transcript sequence path set exceeds the compiler bound",
            ));
        }
        let mut next = BTreeSet::new();
        for prefix in &paths {
            for suffix in &transcript.paths {
                let mut sources = prefix.sources.clone();
                sources.extend_from_slice(&suffix.sources);
                sources.sort_unstable();
                next.insert(TranscriptPath {
                    stdout_sites: prefix
                        .stdout_sites
                        .checked_add(suffix.stdout_sites)
                        .ok_or_else(|| {
                            transcript_error(function, "stdout_write site count overflowed")
                        })?,
                    stderr_sites: prefix
                        .stderr_sites
                        .checked_add(suffix.stderr_sites)
                        .ok_or_else(|| {
                            transcript_error(function, "stderr_write site count overflowed")
                        })?,
                    stdout_append_sites: prefix
                        .stdout_append_sites
                        .checked_add(suffix.stdout_append_sites)
                        .ok_or_else(|| {
                            transcript_error(function, "stdout_append site count overflowed")
                        })?,
                    stderr_append_sites: prefix
                        .stderr_append_sites
                        .checked_add(suffix.stderr_append_sites)
                        .ok_or_else(|| {
                            transcript_error(function, "stderr_append site count overflowed")
                        })?,
                    sources,
                });
            }
        }
        paths = next.into_iter().collect();
    }
    Ok(TranscriptSummary { paths })
}

fn transcript_path_bytes(function: &str, path: &TranscriptPath) -> Result<u64, CapacityError> {
    let append_sites = path
        .stdout_append_sites
        .checked_add(path.stderr_append_sites)
        .ok_or_else(|| transcript_error(function, "append site count overflowed"))?;
    if append_sites != 0 {
        if path.stdout_sites != 0 || path.stderr_sites != 0 {
            return Err(transcript_error(
                function,
                "legacy transcript writes and runtime-bounded appends cannot share an executable path",
            ));
        }
        return Ok(MAX_COMBINED_TRANSCRIPT_BYTES);
    }
    let mut fixed = 0u64;
    let mut arguments = 0u64;
    let mut stdin = 0u64;
    let mut unknown = 0u64;
    for source in &path.sources {
        match source {
            TranscriptSource::Fixed(bytes) => {
                fixed = fixed.checked_add(*bytes).ok_or_else(|| {
                    transcript_error(function, "fixed transcript byte sum overflowed")
                })?;
            }
            TranscriptSource::CommandArguments => arguments += 1,
            TranscriptSource::Stdin => stdin += 1,
            TranscriptSource::Unknown => unknown += 1,
        }
    }
    if arguments > 1 {
        return Err(transcript_error(
            function,
            "one command-argument root is published more than once on an executable path",
        ));
    }
    if stdin > 1 {
        return Err(transcript_error(
            function,
            "one stdin root is published more than once on an executable path",
        ));
    }
    let dynamic = arguments + stdin + unknown;
    if unknown != 0 && path.sources.len() > 1 {
        return Err(transcript_error(
            function,
            "an unauthenticated slice root cannot share a transcript path",
        ));
    }
    if fixed != 0 && dynamic != 0 {
        return Err(transcript_error(
            function,
            "fixed bytes cannot be added to an invocation-bounded transcript root",
        ));
    }
    let bytes = if dynamic == 0 {
        fixed
    } else {
        MAX_COMBINED_TRANSCRIPT_BYTES
    };
    if bytes > MAX_COMBINED_TRANSCRIPT_BYTES {
        return Err(transcript_error(
            function,
            format!(
                "combined stdout/stderr path admits {bytes} bytes; limit is {MAX_COMBINED_TRANSCRIPT_BYTES}"
            ),
        ));
    }
    Ok(bytes)
}

impl TranscriptPath {
    fn has_output(&self) -> bool {
        self.stdout_sites != 0
            || self.stderr_sites != 0
            || self.stdout_append_sites != 0
            || self.stderr_append_sites != 0
    }
}

fn require_identity(
    identity: &str,
    function: Option<&str>,
    kind: &str,
) -> Result<(), CapacityError> {
    if identity.is_empty() || identity.contains('\0') {
        return Err(invariant(
            function,
            format!("{kind} identity must be nonempty and NUL-free"),
        ));
    }
    Ok(())
}

fn array_error(function: &str, detail: impl Into<String>) -> CapacityError {
    CapacityError {
        diagnostic: CapacityDiagnostic::Array,
        function: Some(function.to_owned()),
        detail: detail.into(),
        witness_help: None,
    }
}

fn allocation_error(function: &str, detail: impl Into<String>) -> CapacityError {
    CapacityError {
        diagnostic: CapacityDiagnostic::Allocation,
        function: Some(function.to_owned()),
        detail: detail.into(),
        witness_help: None,
    }
}

fn transcript_error(function: &str, detail: impl Into<String>) -> CapacityError {
    CapacityError {
        diagnostic: CapacityDiagnostic::Transcript,
        function: Some(function.to_owned()),
        detail: detail.into(),
        witness_help: None,
    }
}

fn invariant(function: Option<&str>, detail: impl Into<String>) -> CapacityError {
    CapacityError {
        diagnostic: CapacityDiagnostic::Invariant,
        function: function.map(str::to_owned),
        detail: detail.into(),
        witness_help: None,
    }
}

fn flow_node_bound(function: &str) -> CapacityError {
    invariant(
        Some(function),
        "capacity flow exceeds the compiler node bound",
    )
}

#[path = "byte_data_capacity/fused.rs"]
#[allow(
    clippy::duplicate_mod,
    reason = "Run the same controls against independent receivers."
)]
mod fused;

#[cfg(test)]
#[path = "byte_data_capacity/tests.rs"]
#[allow(
    clippy::duplicate_mod,
    reason = "Run the same controls against independent receivers."
)]
mod tests;

#[cfg(test)]
#[path = "byte_data_capacity/fused_tests.rs"]
#[allow(
    clippy::duplicate_mod,
    reason = "Run the same controls against independent receivers."
)]
mod fused_tests;

#[cfg(test)]
#[path = "byte_data_capacity/before.rs"]
#[allow(
    dead_code,
    reason = "complete historical receiver retained for independent test comparisons"
)]
pub(crate) mod before;
#[path = "byte_data_capacity/operations.rs"]
mod operations;
#[path = "byte_data_capacity/witnesses.rs"]
pub(crate) mod witnesses;
