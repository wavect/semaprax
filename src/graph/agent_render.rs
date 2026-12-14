//! Exact byte-budget fitting for agent-context responses (REF-10).
//!
//! Outside an active builder budget, a response is evaluated as constant envelope fragments around its
//! self-describing `used_bytes` value plus the already rendered, immutable
//! fact payloads. The fitter sizes candidate selections from those fragments
//! and cached fact lengths, and materializes only the response it returns.
//! The fragments are produced by the same canonical `format!` calls that
//! emit the response, so sizing and emission share every field and escaping
//! rule. `AgentResponse::materialize` re-checks the emitted length.

use super::work_counter::{record, Work};
use super::*;

/// A fact whose canonical JSON is rendered once and only borrowed afterwards.
pub(super) trait AgentFactJson {
    fn fact_json(&self) -> &str;
    fn id(&self) -> &DeclarationId;
}

impl AgentFactJson for AgentFunctionFact {
    fn fact_json(&self) -> &str {
        &self.json
    }

    fn id(&self) -> &DeclarationId {
        &self.id
    }
}

impl AgentFactJson for AgentFunctionFactV2<'_> {
    fn fact_json(&self) -> &str {
        &self.json
    }

    fn id(&self) -> &DeclarationId {
        &self.id
    }
}

/// A query starts with its node-limited prefix and drops one trailing fact
/// at a time. Lengths exclude separators, which belong to the envelope.
pub(super) struct Selection<'f, F> {
    pub(super) facts: &'f [F],
    pub(super) selected: usize,
    pub(super) selected_bytes: usize,
    pub(super) omitted_bytes: usize,
    pub(super) node_limited: usize,
    // Exactly the range selected..node_limited, indexed once as facts drop.
    byte_omitted: BTreeMap<&'f DeclarationId, (&'f F, usize)>,
}

impl<'f, F: AgentFactJson> Selection<'f, F> {
    pub(super) fn new(facts: &'f [F], max_nodes: usize) -> Self {
        let selected = facts.len().min(max_nodes);
        let (included, omitted) = facts.split_at(selected);
        Self {
            facts,
            selected,
            selected_bytes: included.iter().map(|fact| fact.fact_json().len()).sum(),
            omitted_bytes: omitted.iter().map(|fact| fact.fact_json().len()).sum(),
            node_limited: selected,
            byte_omitted: BTreeMap::new(),
        }
    }

    pub(super) fn omitted_fact(&self, id: &DeclarationId) -> Option<&'f F> {
        self.byte_omitted.get(id).map(|&(fact, _)| fact)
    }

    pub(super) fn required_bytes(&self, id: &DeclarationId) -> Option<usize> {
        self.byte_omitted.get(id).map(|&(_, bytes)| bytes)
    }

    pub(super) fn omit_last(&mut self, required: usize) {
        self.selected -= 1;
        let fact = &self.facts[self.selected];
        self.byte_omitted.insert(fact.id(), (fact, required));
        let bytes = fact.fact_json().len();
        self.selected_bytes -= bytes;
        self.omitted_bytes += bytes;
    }
}

/// Keep the original join and append sequence when the caller has installed
/// a builder budget. Its first refusal and cumulative charges are observable.
pub(super) fn charged_join(facts: &[impl AgentFactJson]) -> Option<String> {
    crate::bounded_output::active_remaining().map(|_| {
        facts
            .iter()
            .map(AgentFactJson::fact_json)
            .collect::<Vec<_>>()
            .budgeted_join(",")
    })
}

pub(super) enum Response<'f, F> {
    Charged(String),
    Deferred(AgentResponse<'f, F>),
}

impl<F: AgentFactJson> Response<'_, F> {
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Charged(text) => text.len(),
            Self::Deferred(response) => response.used_bytes,
        }
    }

    pub(super) fn materialize(self) -> Result<String, Diagnostic> {
        match self {
            Self::Charged(text) => Ok(text),
            Self::Deferred(response) => response.materialize(),
        }
    }

    pub(super) fn charged(render: impl Fn(usize) -> String) -> Self {
        record(Work::ResponseSizeEvaluation, 1);
        let mut used_bytes = 0;
        loop {
            let output = render(used_bytes);
            record(Work::FullResponseMaterialization, 1);
            record(Work::MaterializedResponseBytes, output.len());
            if output.len() == used_bytes {
                return Self::Charged(output);
            }
            used_bytes = output.len();
        }
    }
}

/// One exact candidate response: `head`, the decimal `used_bytes`, `tail`,
/// the comma-joined selected facts, and the closing `]}`.
pub(super) struct AgentResponse<'f, F> {
    head: String,
    tail: String,
    facts: &'f [F],
    used_bytes: usize,
}

const RESPONSE_CLOSE: &str = "]}";

fn decimal_width(mut value: usize) -> usize {
    let mut width = 1;
    while value >= 10 {
        value /= 10;
        width += 1;
    }
    width
}

impl<'f, F: AgentFactJson> AgentResponse<'f, F> {
    /// Fix `used_bytes` exactly as the former render loop did: start at zero
    /// and re-evaluate with the previous length until it is self-consistent.
    /// Only the decimal width of `used_bytes` varies between evaluations.
    pub(super) fn new(head: String, tail: String, facts: &'f [F], fact_bytes: usize) -> Self {
        record(Work::ResponseSizeEvaluation, 1);
        record(Work::EnvelopeFragmentBytes, head.len() + tail.len());
        let joined_facts = fact_bytes.saturating_add(facts.len().saturating_sub(1));
        let fixed = head
            .len()
            .saturating_add(tail.len())
            .saturating_add(joined_facts)
            .saturating_add(RESPONSE_CLOSE.len());
        let mut used_bytes = 0;
        loop {
            let actual = fixed.saturating_add(decimal_width(used_bytes));
            if actual == used_bytes {
                break;
            }
            used_bytes = actual;
        }
        Self {
            head,
            tail,
            facts,
            used_bytes,
        }
    }

    fn materialize(self) -> Result<String, Diagnostic> {
        debug_assert!(crate::bounded_output::active_remaining().is_none());
        let mut output = String::with_capacity(self.used_bytes);
        output.push_str(&self.head);
        write!(output, "{}", self.used_bytes).expect("writing to a string cannot fail");
        output.push_str(&self.tail);
        for (index, fact) in self.facts.iter().enumerate() {
            if index > 0 {
                output.push(',');
            }
            output.push_str(fact.fact_json());
        }
        output.push_str(RESPONSE_CLOSE);
        record(Work::FullResponseMaterialization, 1);
        record(Work::MaterializedResponseBytes, output.len());
        if output.len() != self.used_bytes {
            return Err(Diagnostic::io(
                "SPX-G004",
                format!(
                    "agent context response emitted {} bytes but was sized as {}",
                    output.len(),
                    self.used_bytes
                ),
            ));
        }
        Ok(output)
    }
}

// Share each schema's exact format literals between the two accounting paths.
// The charged path must evaluate all arguments anew on every length iteration.
macro_rules! response {
    ($joined:expr, $facts:expr, $bytes:expr,
     $head:literal, [$($before:expr),* $(,)?],
     $tail:literal, [$($after:expr),* $(,)?] $(,)?) => {
        if let Some(joined) = $joined {
            agent_render::Response::charged(|used_bytes| {
                format!(concat!($head, "{}", $tail, "{}]}}"), $($before,)* used_bytes, $($after,)* joined)
            })
        } else {
            agent_render::Response::Deferred(agent_render::AgentResponse::new(
                format!($head, $($before),*),
                format!($tail, $($after),*),
                $facts, $bytes,
            ))
        }
    };
}

pub(super) use response;
