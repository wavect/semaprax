//! Distinct local constructor proof in an imported module; no import discount.
//! No auxiliary-carrier count, name index or pointer alone grants identity scope.
#[cfg(test)]
use super::local;
use super::{compiler, Context, Costs, Failure, Function, Index, Invoice, Program, MAX_HEADERS};
type Error = Failure;

// These loans can only be formed after the full ordinary/local source check.
// The surrounding Session owns their exact immutable Context and Invoice.
// Keep the entire old checked-loan invoice below. Read arity directly from
// the sealed immutable function and reuse the two freed words for the filter.
type CheckedFunction<'p> = (&'p Function, usize);

#[derive(Default)]
struct Aliases {
    bits: usize,
    // Sum of (alias bytes + 1). Zero until an entire qualifying scan succeeds.
    #[cfg(not(target_pointer_width = "64"))]
    base: usize,
    #[cfg(target_pointer_width = "64")]
    base: u32,
    #[cfg(target_pointer_width = "64")]
    suffix: u32,
}

// Every successful alias comparison pays at least the increment of base.
// The two words and all their outer moves stay under the old layout bound.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(super::WORK <= u32::MAX as usize);

// Actual/formal text, byte slice, last byte, fold, mask, narrowing or
// widening of the bounded sum, selected branch and returned discriminants.
#[cfg(target_pointer_width = "64")]
type Suffix<'a> = (
    [&'a Invoice; 2],
    [&'a String; 2],
    [&'a str; 2],
    [&'a [u8]; 2],
    [Option<&'a u8>; 2],
    [Option<u8>; 2],
    [u8; 4],
    [usize; 12],
    [u32; 8],
    [bool; 4],
    [Result<(), Failure>; 2],
);

#[cfg(target_pointer_width = "64")]
fn suffix_bit(name: &str) -> u32 {
    let last = usize::from(name.as_bytes().last().copied().unwrap_or(0));
    1u32 << (((last * 13) ^ name.len()) % 32)
}

#[cfg(all(test, target_pointer_width = "64"))]
#[path = "suffix_tests.rs"]
mod suffix_tests;

const _: () = assert!(
    std::mem::size_of::<(Option<&Function>, Option<&Function>, Aliases)>()
        == 2 * std::mem::size_of::<Option<CheckedFunction<'_>>>()
);

pub(in crate::workspace_graph::expected_projection) struct Session<'p, 'a> {
    context: Context<'p, 'a>,
    invoice: Invoice,
    slots: usize,
    exhausted: bool,
    excluded: bool,
    // One-based position of this exact Program in the sealed slice. Zero
    // means unproved. The full Session, Option and moves are paid as before.
    provider: u8,
    owner: Option<&'p Function>,
    target: Option<&'p Function>,
    aliases: Aliases,
}
type Eligibility<'p> = (
    &'p Program,
    &'p Program,
    &'p Vec<Function>,
    &'p Vec<Function>,
    &'p Vec<crate::ast::InterfaceDeclaration>,
    &'p Vec<crate::ast::InterfaceDeclaration>,
    &'p Vec<crate::ast::ProtocolDeclaration>,
    &'p Vec<crate::ast::ProtocolDeclaration>,
    &'p Vec<crate::ast::ProtocolImplementation>,
    &'p Vec<crate::ast::ProtocolImplementation>,
    &'p Vec<crate::ast::SessionProtocolDeclaration>,
    &'p Vec<crate::ast::SessionProtocolDeclaration>,
    &'p Vec<crate::ast::AgentDeclaration>,
    &'p Vec<crate::ast::AgentDeclaration>,
    usize,
    usize,
    bool,
    bool,
    bool,
    bool,
    bool,
    bool,
    bool,
    bool,
);
type Acquire<'p, 'a> = (
    Eligibility<'p>,
    Context<'p, 'a>,
    Context<'p, 'a>,
    Session<'p, 'a>,
    Session<'p, 'a>,
    Option<Session<'p, 'a>>,
    Option<Session<'p, 'a>>,
    Result<Invoice, Failure>,
    Result<Invoice, Failure>,
    usize,
    usize,
    Option<usize>,
    Result<usize, Failure>,
    bool,
);

// A clear bit rules out equality. A set bit never establishes anything.
// Both the byte and the length are folded, including for non-ASCII inputs.
fn bit(name: &str) -> usize {
    let first = usize::from(name.as_bytes().first().copied().unwrap_or(0));
    1usize << (((first * 13) ^ name.len()) % usize::BITS as usize)
}

// Before lending the two words, cover the new actual/formal references,
// selector, probe, folded key, checked aggregate work and return boundaries.
// Acquire and finish already price the entire unchanged Session and options.
macro_rules! check_aliases {
    ($held:ident, $context:ident, $function:ident) => {{
        #[cfg(test)]
        let previous = alias_tests::previous();
        #[cfg(not(test))]
        let previous = false;
        if !previous {
            $held.invoice.pay::<(
                &mut Aliases,
                &mut Aliases,
                &Invoice,
                &Invoice,
                &Function,
                &Function,
                [&Vec<crate::ast::ModuleUse>; 2],
                [&String; 2],
                [&str; 4],
                [&[u8]; 4],
                [Option<&u8>; 2],
                [Option<u8>; 2],
                [u8; 4],
                [usize; 32],
                [Option<usize>; 4],
                [bool; 8],
                [Result<(), Failure>; 4],
                [Result<bool, Failure>; 4],
            )>()?;
        }
        if !previous && $held.aliases.base == 0 && $context.program.module_uses.len() >= 8 {
            unaliased::<true>($context, $function, &$held.invoice, &mut $held.aliases)?
        } else {
            unaliased::<false>($context, $function, &$held.invoice, &mut $held.aliases)?
        }
    }};
}

impl<'p, 'a> Session<'p, 'a> {
    // observe validates all three immutable loans before every invocation.
    // The local invoice still covers the full function and authored lookup.
    // Its extension pays both session receivers, position and iterator
    // arithmetic, conversion, slice probe, work and refusal receivers.
    fn local_function(&mut self, function: &Function) -> Result<bool, Failure> {
        #[cfg(test)]
        if provider_tests::previous() {
            return local(self.context, function, &self.invoice);
        }
        let context = self.context;
        let invoice = &self.invoice;
        invoice.pay::<(
            super::invoice::Local<'_, '_>,
            [&mut Self; 2],
            [&std::slice::Iter<'_, Program>; 2],
            [&[Program]; 3],
            [Option<&Program>; 2],
            [&Program; 4],
            [usize; 12],
            [Result<u8, std::num::TryFromIntError>; 2],
            [u8; 6],
            [bool; 6],
            [Result<(), Failure>; 4],
            [Result<bool, Failure>; 2],
        )>()?;
        if self.provider == 0 {
            let mut programs = context.programs.iter();
            loop {
                invoice.pay::<super::invoice::Provider<'_>>()?;
                let Some(program) = programs.next() else {
                    return Ok(false);
                };
                invoice.work(1)?;
                if std::ptr::eq(program, context.program) {
                    // next consumed this element, so the difference is
                    // positive. Oversized private contexts keep scanning.
                    let position = context.programs.len() - programs.len();
                    self.provider = u8::try_from(position).unwrap_or(0);
                    break;
                }
            }
        } else {
            // Every old visited program still consumes one work unit. A
            // failed debit exhausts the same session, including on rollback.
            let position = usize::from(self.provider);
            invoice.work(position)?;
            let Some(program) = context.programs.get(position - 1) else {
                return Err(Failure::Foreign);
            };
            if !std::ptr::eq(program, context.program) {
                return Err(Failure::Foreign);
            }
        }
        invoice.work(
            function
                .stable_id
                .len()
                .saturating_add(context.authored.len())
                .saturating_add(1),
        )?;
        let Some(target) = context.authored.get(function.stable_id.as_str()) else {
            return Ok(false);
        };
        let Some(held) = target.function else {
            return Ok(false);
        };
        Ok(target.kind == super::super::super::AuthoredKind::Function
            && target.explicit
            && target.module == context.program.module
            && target.path == context.program.path
            && std::ptr::eq(held, function))
    }

    pub(in crate::workspace_graph::expected_projection) fn eligible(program: &Program) -> bool {
        // Each constructor independently excludes ALL competing import aliases,
        // including on retained-only passes; lookup's flag is not that proof.
        program.functions.len() <= MAX_HEADERS
            && program.interfaces.is_empty()
            && program.protocols.is_empty()
            && program.implementations.is_empty()
            && program.session_protocols.is_empty()
            && program.agents.is_empty()
    }

    pub(in crate::workspace_graph::expected_projection) fn checkpoint(
        current: &Option<Self>,
    ) -> usize {
        current.as_ref().map_or(0, |held| held.slots)
    }

    // Closed caller prerequisite: owner and target come from this Context's
    // actual Program.functions traversal/unique Source::Function lookup. This
    // authenticates that loan; an arbitrary fabricated Index plus copied
    // Function is not a membership witness for this internal entry.
    pub(in crate::workspace_graph::expected_projection) fn observe(
        current: &mut Option<Self>,
        context: Context<'p, 'a>,
        owner: &'p Function,
        target: &'p Function,
        arity: usize,
    ) -> Result<(), Error> {
        let result = (|| {
            if current.is_none() {
                let invoice = Invoice::acquire_with::<Acquire<'p, 'a>>()?;
                *current = Some(Self {
                    context,
                    invoice,
                    slots: 0,
                    exhausted: false,
                    excluded: !Self::eligible(context.program),
                    provider: 0,
                    owner: None,
                    target: None,
                    aliases: Aliases { bits: 0, base: 0 },
                });
            }
            let held = current.as_mut().expect("fresh local certificate lender");
            held.invoice.pay::<(
                &mut Option<Self>,
                &mut Option<Self>,
                &mut Self,
                &mut Self,
                Context<'p, 'a>,
                Context<'p, 'a>,
                &Program,
                &Program,
                &Program,
                &Program,
                &Index<'a>,
                &Index<'a>,
                &Index<'a>,
                &Index<'a>,
                &[Program],
                &[Program],
                &[Program],
                &[Program],
                &Function,
                &Function,
                &Function,
                &Function,
                usize,
                usize,
                Result<(), Failure>,
                Result<(), Failure>,
                bool,
                bool,
                bool,
                bool,
                Option<usize>,
                usize,
                CheckedFunction<'p>,
                CheckedFunction<'p>,
                Option<CheckedFunction<'p>>,
                Option<CheckedFunction<'p>>,
                &Option<CheckedFunction<'p>>,
                &Option<CheckedFunction<'p>>,
                &CheckedFunction<'p>,
                &CheckedFunction<'p>,
                &CheckedFunction<'p>,
                &Option<CheckedFunction<'p>>,
                &Vec<crate::ast::Param>,
                &Vec<crate::ast::Param>,
                usize,
                usize,
                Result<(), Error>,
                Result<(), Error>,
                &Function,
                &Function,
                &Function,
                &Function,
                &Function,
                &Function,
                &Function,
                &Function,
                bool,
                bool,
                bool,
                bool,
            )>()?;
            if !std::ptr::eq(held.context.program, context.program)
                || !std::ptr::eq(held.context.authored, context.authored)
                || !std::ptr::eq(held.context.programs, context.programs)
            {
                return Err(Failure::Foreign);
            }
            if held.excluded || held.exhausted {
                return Ok(());
            }
            // Pointer equality is only lookup of a SEALED constructor loan,
            // never its creation. No result escapes this exact lender/context;
            // both immutable source owners remain borrowed until finish.
            if !matches!(&held.owner, Some(checked) if std::ptr::eq(*checked, owner)) {
                if !record_signatures::ordinary(context, owner, &held.invoice)?
                    || !held.local_function(owner)?
                    || !check_aliases!(held, context, owner)
                {
                    return Ok(());
                }
                held.owner = Some(owner);
            }
            if !matches!(&held.target, Some(checked) if std::ptr::eq(*checked, target)) {
                if !record_signatures::ordinary(context, target, &held.invoice)?
                    || !held.local_function(target)?
                    || compiler(&target.name, &held.invoice)?
                    || !check_aliases!(held, context, target)
                {
                    return Ok(());
                }
                held.target = Some(target);
            }
            let Some(target) = &held.target else {
                unreachable!("authenticated target loan");
            };
            if target.params.len() == arity {
                held.slots = held.slots.checked_add(1).ok_or(Failure::Arithmetic)?;
            }
            Ok(())
        })();
        match result {
            Err(Failure::Work) => {
                if let Some(held) = current {
                    held.slots = 0;
                    held.exhausted = true;
                }
                Ok(())
            }
            other => other,
        }
    }

    pub(in crate::workspace_graph::expected_projection) fn rollback(
        current: &mut Option<Self>,
        before: usize,
    ) -> Result<(), Error> {
        if let Some(held) = current {
            held.invoice.pay::<(
                &mut Self,
                &mut Self,
                &mut Option<Self>,
                &mut Option<Self>,
                usize,
                usize,
                bool,
                bool,
                Result<(), Failure>,
                Result<(), Error>,
                Result<(), Error>,
            )>()?;
            if held.exhausted {
                held.slots = 0;
            } else if before <= held.slots {
                held.slots = before;
            } else {
                return Err(Failure::Foreign);
            }
        }
        Ok(())
    }

    #[allow(
        clippy::let_and_return,
        reason = "retain separately invoiced receiving and returned Result owners"
    )]
    pub(in crate::workspace_graph::expected_projection) fn finish(
        current: Option<Self>,
        context: Context<'p, 'a>,
    ) -> Result<Costs, Error> {
        let Some(held) = current else {
            return Ok(Costs { slots: 0, bytes: 0 });
        };
        let result = (|| {
            held.invoice.pay::<(
                Self,
                Self,
                Context<'p, 'a>,
                Context<'p, 'a>,
                &Invoice,
                &Invoice,
                Costs,
                Costs,
                Result<Costs, Failure>,
                Result<Costs, Error>,
                Result<Costs, Error>,
                &Program,
                &Program,
                &Program,
                &Program,
                &Index<'a>,
                &Index<'a>,
                &Index<'a>,
                &Index<'a>,
                &[Program],
                &[Program],
                &[Program],
                &[Program],
                bool,
                bool,
                bool,
            )>()?;
            if !std::ptr::eq(held.context.program, context.program)
                || !std::ptr::eq(held.context.authored, context.authored)
                || !std::ptr::eq(held.context.programs, context.programs)
            {
                return Err(Failure::Foreign);
            }
            Ok(Costs {
                slots: held.slots,
                bytes: held.invoice.bytes(),
            })
        })();
        result
    }
}

// A local Source::Function loan cannot borrow an alias's resolution priority.
// This scan is independent of include_imports and of the alias target's kind,
// provider existence, arity or validity. Every matching spelling closes proof.
fn unaliased<const BUILD: bool>(
    context: Context<'_, '_>,
    function: &Function,
    invoice: &Invoice,
    filter: &mut Aliases,
) -> Result<bool, Failure> {
    let count = context.program.module_uses.len();
    #[cfg(all(test, target_pointer_width = "64"))]
    let suffix = !suffix_tests::previous() && !provider_tests::previous();
    #[cfg(all(not(test), target_pointer_width = "64"))]
    let suffix = true;

    let clear = filter.base != 0 && filter.bits & bit(&function.name) == 0;
    #[cfg(target_pointer_width = "64")]
    let clear = if suffix && filter.base != 0 {
        invoice.pay::<Suffix<'_>>()?;
        clear || filter.suffix & suffix_bit(&function.name) == 0
    } else {
        clear
    };
    if clear {
        // Exactly the work of all count unsuccessful comparisons. Overflow
        // necessarily exceeds WORK, just like the original sequential walk.
        #[cfg(target_pointer_width = "64")]
        let base = filter.base as usize;
        #[cfg(not(target_pointer_width = "64"))]
        let base = filter.base;
        invoice.work(base.saturating_add(count.saturating_mul(function.name.len())))?;
        return Ok(true);
    }
    let mut pending = Aliases::default();
    invoice.pay::<(
        Context<'_, '_>,
        Context<'_, '_>,
        &Function,
        &Function,
        &Invoice,
        &Invoice,
        &Vec<crate::ast::ModuleUse>,
        &Vec<crate::ast::ModuleUse>,
        &[crate::ast::ModuleUse],
        &[crate::ast::ModuleUse],
        &[crate::ast::ModuleUse],
        &[crate::ast::ModuleUse],
        std::slice::Iter<'_, crate::ast::ModuleUse>,
        std::slice::Iter<'_, crate::ast::ModuleUse>,
        Result<bool, Failure>,
        Result<bool, Failure>,
    )>()?;
    let mut aliases = context.program.module_uses.iter();
    loop {
        invoice.pay::<(
            &Invoice,
            &Invoice,
            &mut std::slice::Iter<'_, crate::ast::ModuleUse>,
            &mut std::slice::Iter<'_, crate::ast::ModuleUse>,
            Option<&crate::ast::ModuleUse>,
            Option<&crate::ast::ModuleUse>,
            &crate::ast::ModuleUse,
            &crate::ast::ModuleUse,
            &String,
            &String,
            &String,
            &String,
            &String,
            &String,
            &String,
            &String,
            &str,
            &str,
            &str,
            &str,
            &str,
            &str,
            &str,
            &str,
            usize,
            usize,
            usize,
            usize,
            usize,
            usize,
            usize,
            usize,
            bool,
            bool,
            Result<(), Failure>,
            Result<(), Failure>,
        )>()?;
        let Some(alias) = aliases.next() else {
            if BUILD {
                *filter = pending;
            }
            return Ok(true);
        };
        invoice.work(
            alias
                .alias
                .len()
                .saturating_add(function.name.len())
                .saturating_add(1),
        )?;
        if str::eq(alias.alias.as_str(), function.name.as_str()) {
            return Ok(false);
        }
        if BUILD {
            // The very same scan supplies every key. Neither a matching
            // alias nor an interrupted scan publishes a partial negative.
            type Fold<'a> = (
                [&'a Invoice; 2],
                [&'a String; 4],
                [&'a str; 4],
                [&'a [u8]; 4],
                [Option<&'a u8>; 2],
                [Option<u8>; 2],
                [u8; 4],
                [usize; 20],
                [Result<(), Failure>; 2],
            );
            #[cfg(target_pointer_width = "64")]
            if suffix {
                invoice.pay::<(Fold<'_>, Suffix<'_>)>()?;
                pending.suffix |= suffix_bit(&alias.alias);
            } else {
                invoice.pay::<Fold<'_>>()?;
            }
            #[cfg(not(target_pointer_width = "64"))]
            invoice.pay::<Fold<'_>>()?;
            pending.bits |= bit(&alias.alias);
            // The preceding successful work debit bounds this sum by WORK.
            #[cfg(target_pointer_width = "64")]
            {
                pending.base += (alias.alias.len() + 1) as u32;
            }
            #[cfg(not(target_pointer_width = "64"))]
            {
                pending.base += alias.alias.len() + 1;
            }
        }
    }
}

#[cfg(test)]
#[path = "provider_tests.rs"]
mod provider_tests;

#[cfg(test)]
#[path = "alias_tests.rs"]
mod alias_tests;

#[cfg(test)]
#[path = "modular_tests.rs"]
pub(in crate::workspace_graph::expected_projection) mod tests;

#[path = "record_signatures.rs"]
mod record_signatures;

#[cfg(test)]
use super::ordinary;
#[cfg(test)]
#[path = "record_before.rs"]
pub(in crate::workspace_graph::expected_projection) mod record_before;
