//! Invocation-local, host-selected limits for the hosted language-command lane.
//! No source authority or ambient host capability is introduced here.
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct EffectLimit {
    pub minimum: u64,
    /// `None` leaves this counter unlimited; zero forbids any operation.
    pub maximum: Option<u64>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CommandEffectLimits {
    pub arguments_read: EffectLimit,
    pub stdin_read: EffectLimit,
    pub stdout_write: EffectLimit,
    pub stderr_write: EffectLimit,
}

impl CommandEffectLimits {
    pub(crate) fn as_array(&self) -> [EffectLimit; 4] {
        [
            self.arguments_read,
            self.stdin_read,
            self.stdout_write,
            self.stderr_write,
        ]
    }
    pub(crate) fn valid(&self) -> bool {
        self.as_array()
            .iter()
            .all(|l| l.maximum.is_none_or(|max| l.minimum <= max))
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HostedCommandBudget {
    /// One fresh frame for the whole command invocation.
    pub invocation: CommandEffectLimits,
    /// Optional fresh frames for calls to the selected functions, each named by
    /// its persistent ID or by the canonical ID of one generic instance.
    pub functions: BTreeMap<String, CommandEffectLimits>,
    /// Maximum retained redacted events (0..=256).
    pub max_events: usize,
}

/// Check a hosted command and its budget before acquiring stdin. Uses the same
/// entry, closure, argument and scope checks as execution. The live invocation
/// must still validate its complete input snapshot and enforce the budget.
/// `file_effects` comes from `filesystem_provider::module_effects`.
pub fn preview_command_budget(
    program: &crate::hir::ResolvedProgram,
    entry_id: &str,
    arguments: &[String],
    max_steps: usize,
    budget: &HostedCommandBudget,
    file_effects: &[&str],
    clock_ms: Option<i64>,
) -> Result<(), Vec<crate::diagnostic::Diagnostic>> {
    super::prepare_hosted_command(
        program,
        entry_id,
        arguments,
        &[],
        max_steps,
        Some(budget),
        file_effects,
        clock_ms,
    )
    .map(|_| ())
}

/// The ID by which a budget selects `function`. An instance keeps the
/// declaration ID of its template, so its own ID is read from its body.
pub(crate) fn scope_id(function: &crate::hir::ResolvedFunction) -> &str {
    // `function-execution:92:semaprax.function-execution.v1:generic:50:` comes
    // before the ID; the two numbers are lengths.
    let instance = || {
        let body = function.body.id.as_str();
        let execution = body
            .strip_prefix("function-execution:")?
            .strip_suffix(":expression:4:body")?;
        let (_, instance) = execution.split_once(":semaprax.function-execution.v1:generic:")?;
        Some(instance.split_once(':')?.1)
    };
    instance().unwrap_or(function.id.as_str())
}

/// Why `budget` names something that this command cannot call, if it does.
pub(super) fn unknown_scope(
    program: &crate::hir::ResolvedProgram,
    budget: &HostedCommandBudget,
    admitted: &BTreeMap<&str, &crate::hir::ResolvedFunction>,
) -> Option<String> {
    let id = budget
        .functions
        .keys()
        .find(|id| !admitted.contains_key(id.as_str()))?;
    let mut instances = program.function_instances.iter();
    Some(
        match instances.find(|instance| instance.template.as_str() == id) {
            Some(instance) => format!(
                "budget function `{id}` is generic; name one of its instances, such as `{}`",
                instance.id
            ),
            None => "budget function is not an admitted persistent function or generic instance"
                .to_owned(),
        },
    )
}

/// Reuse hosted admission without evaluating a command or accessing its inputs.
/// Standalone emitters have no redacted event channel.
pub(crate) fn validate_command_frames(
    program: &crate::hir::ResolvedProgram,
    entry_id: &str,
    budget: &HostedCommandBudget,
) -> Result<(), crate::diagnostic::Diagnostic> {
    if budget.max_events != 0 {
        return Err(super::option_error(
            "compiled command frames cannot retain events".to_owned(),
        ));
    }
    // Let the existing line command emitter handle invocation-only admission.
    if budget.functions.is_empty() && budget.invocation.valid() {
        return Ok(());
    }
    // A compiled command takes its time from the host at run time.
    let clock = Some(0);
    let prepared =
        super::prepare_hosted_command(program, entry_id, &[], &[], 1, Some(budget), &[], clock)
            .map_err(|errors| {
                errors.into_iter().next().unwrap_or_else(|| {
                    super::option_error("compiled command frame admission failed".to_owned())
                })
            })?;
    // A failed minimum at the function boundary cannot adopt an owned return.
    for id in budget.functions.keys() {
        if !prepared
            .admitted
            .get(id.as_str())
            .is_some_and(|function| crate::hir::is_scalar_resolved_type(&function.return_type))
        {
            return Err(super::option_error(format!(
                "compiled command frame `{id}` requires a scalar return"
            )));
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommandEffect {
    ArgumentsRead,
    StdinRead,
    StdoutWrite,
    StderrWrite,
}
impl CommandEffect {
    fn index(self) -> usize {
        match self {
            Self::ArgumentsRead => 0,
            Self::StdinRead => 1,
            Self::StdoutWrite => 2,
            Self::StderrWrite => 3,
        }
    }
    fn all() -> [Self; 4] {
        [
            Self::ArgumentsRead,
            Self::StdinRead,
            Self::StdoutWrite,
            Self::StderrWrite,
        ]
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BudgetFailureKind {
    Maximum,
    Minimum,
    CounterOverflow,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BudgetFailure {
    pub kind: BudgetFailureKind,
    /// `None` is the enclosing invocation; otherwise a selected stable ID.
    pub function: Option<String>,
    pub effect: CommandEffect,
    pub used: u64,
    pub limit: u64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BudgetEvent {
    pub effect: CommandEffect,
    /// Invocation-wide successful charges, not the value of an operation.
    pub used: u64,
    pub denied: bool,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostedBudgetObservation {
    pub limits: HostedCommandBudget,
    pub used: [u64; 4],
    pub failure: Option<BudgetFailure>,
    pub events: Vec<BudgetEvent>,
    pub dropped_events: u64,
    pub events_truncated: bool,
}

struct Frame {
    function: Option<String>,
    limits: CommandEffectLimits,
    used: [u64; 4],
}
pub(super) struct Meter {
    spec: HostedCommandBudget,
    frames: Vec<Frame>,
    failure: Option<BudgetFailure>,
    events: Vec<BudgetEvent>,
    dropped: u64,
    journal: Option<super::command_journal::CommandJournal>,
}
impl Meter {
    pub(super) fn validate(spec: &HostedCommandBudget) -> bool {
        spec.max_events <= 256
            && spec.functions.len() <= 256
            && spec.invocation.valid()
            && spec
                .functions
                .iter()
                .all(|(id, limits)| !id.is_empty() && id.len() <= 4096 && limits.valid())
    }
    pub(super) fn journal(&self) -> Option<&super::command_journal::CommandJournal> {
        self.journal.as_ref()
    }
    pub(super) fn new(
        spec: HostedCommandBudget,
        journal: Option<super::command_journal::CommandJournal>,
    ) -> Self {
        let frame = Frame {
            function: None,
            limits: spec.invocation.clone(),
            used: [0; 4],
        };
        Self {
            spec,
            frames: vec![frame],
            failure: None,
            events: Vec::new(),
            dropped: 0,
            journal,
        }
    }
    pub(super) fn enter(&mut self, id: &str) -> bool {
        if let Some(limits) = self.spec.functions.get(id) {
            self.frames.push(Frame {
                function: Some(id.to_owned()),
                limits: limits.clone(),
                used: [0; 4],
            });
            true
        } else {
            false
        }
    }
    fn record(&mut self, effect: CommandEffect, denied: bool) {
        let event = BudgetEvent {
            effect,
            used: self.frames[0].used[effect.index()],
            denied,
        };
        if self.events.len() < self.spec.max_events {
            self.events.push(event);
        } else {
            self.dropped = self.dropped.saturating_add(1);
        }
    }
    pub(super) fn charge(&mut self, effect: CommandEffect) -> Result<(), ()> {
        // A selected budget failure is sticky even if settlement reaches a
        // later operation; it cannot be replaced or charge another counter.
        if self.failure.is_some() {
            return Err(());
        }
        let index = effect.index();
        for frame in self.frames.iter().rev() {
            let limit = frame.limits.as_array()[index];
            let used = frame.used[index];
            let reason = if used == u64::MAX {
                Some((BudgetFailureKind::CounterOverflow, u64::MAX))
            } else {
                limit
                    .maximum
                    .filter(|max| used >= *max)
                    .map(|max| (BudgetFailureKind::Maximum, max))
            };
            if let Some((kind, limit)) = reason {
                self.failure = Some(BudgetFailure {
                    kind,
                    function: frame.function.clone(),
                    effect,
                    used,
                    limit,
                });
                if let Some(journal) = &self.journal {
                    journal.deny_attempt();
                }
                self.record(effect, true);
                return Err(());
            }
        }
        for frame in &mut self.frames {
            frame.used[index] += 1;
        }
        self.record(effect, false);
        Ok(())
    }
    fn minimum_failure(frame: &Frame) -> Option<BudgetFailure> {
        CommandEffect::all().into_iter().find_map(|effect| {
            let used = frame.used[effect.index()];
            let minimum = frame.limits.as_array()[effect.index()].minimum;
            (used < minimum).then(|| BudgetFailure {
                kind: BudgetFailureKind::Minimum,
                function: frame.function.clone(),
                effect,
                used,
                limit: minimum,
            })
        })
    }
    pub(super) fn leave(&mut self, normal: bool) -> Result<(), ()> {
        let frame = self.frames.pop().expect("selected function budget frame");
        if normal {
            if let Some(failure) = Self::minimum_failure(&frame) {
                self.failure = Some(failure);
                return Err(());
            }
        }
        Ok(())
    }
    pub(super) fn finish(mut self, normal: bool) -> HostedBudgetObservation {
        if normal && self.failure.is_none() {
            self.failure = Self::minimum_failure(&self.frames[0]);
        }
        HostedBudgetObservation {
            limits: self.spec,
            used: self.frames[0].used,
            failure: self.failure,
            events: self.events,
            dropped_events: self.dropped,
            events_truncated: self.dropped != 0,
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_generic_instance_is_named_by_its_own_id() {
        let source = "module demo;\n@id(\"demo.pick\")\nfn pick<T>(first: T, second: T) -> T { first }\n@id(\"demo.main\")\nfn main() -> i64 { pick<i64>(1, 2) }\n";
        let program = crate::parse(source, std::path::Path::new("demo.spx")).unwrap();
        let resolved = crate::hir::resolve(&program).unwrap();
        let [instance] = resolved.function_instances.as_slice() else {
            panic!("one instance")
        };
        assert_eq!(super::scope_id(&instance.function), instance.id.as_str());
        let main = &resolved.functions[0];
        assert_eq!(super::scope_id(main), "demo.main");
    }
}
