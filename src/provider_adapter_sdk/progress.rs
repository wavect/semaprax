//! Provisional progress captions for the source proposal bridge (#4035).
//!
//! An adapter may report caption fragments beside its proposal stream. They
//! are untrusted selectors, never display text: a complete caption must equal
//! one host-granted static string, and only that static string is rendered.
//! Captions never enter the proposal bytes, the decoder, evidence or a
//! journal. Without a [`DisplayGrant`] the bridge never asks for them.

use std::panic::{catch_unwind, AssertUnwindSafe};

use super::adapter::AdapterPoll;

const MAX_CAPTIONS: usize = 32;
const MAX_CAPTION_BYTES: usize = 256;
const MAX_CAPTION_FRAGMENTS: u32 = 128;

/// The result of one [`super::ProviderAdapter::poll_with_progress`] call.
pub enum ProgressPoll {
    /// An ordinary proposal poll, handled exactly as without a display.
    Proposal(AdapterPoll),
    /// One caption fragment. `sequence` counts fragments across the whole
    /// attempt from zero. A fragment may split a UTF-8 scalar; `end` closes
    /// the current caption.
    Caption {
        sequence: u32,
        utf8: Vec<u8>,
        end: bool,
    },
}

/// The host's answer to one rendered caption.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DisplayControl {
    Continue,
    /// Request an early stop. This does not prove remote cancellation or
    /// that the provider stopped charging.
    Stop,
    /// The display cannot keep up. Nothing is queued, so this stops too.
    Busy,
}

/// Explicit host authority to render a closed set of plain-text captions.
/// Each update is synchronous; no later event is polled until it returns.
pub struct DisplayGrant<'a> {
    captions: Vec<&'static str>,
    render: &'a mut dyn FnMut(&'static str) -> DisplayControl,
}

impl<'a> DisplayGrant<'a> {
    /// Returns `None` unless there are 1 to 32 captions, each 1 to 256 bytes
    /// without control characters, line separators or bidi controls.
    #[must_use]
    pub fn new(
        captions: &[&'static str],
        render: &'a mut dyn FnMut(&'static str) -> DisplayControl,
    ) -> Option<Self> {
        if captions.is_empty()
            || captions.len() > MAX_CAPTIONS
            || !captions.iter().all(|caption| is_plain_caption(caption))
        {
            return None;
        }
        Some(Self {
            captions: captions.to_vec(),
            render,
        })
    }

    /// Renders one granted caption. A panicking display counts as a stop.
    pub(super) fn show(&mut self, caption: &'static str) -> DisplayControl {
        catch_unwind(AssertUnwindSafe(|| (self.render)(caption))).unwrap_or(DisplayControl::Stop)
    }
}

fn is_plain_caption(caption: &str) -> bool {
    (1..=MAX_CAPTION_BYTES).contains(&caption.len())
        && !caption.chars().any(|c| {
            c.is_control()
                || matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}'
                    | '\u{2066}'..='\u{2069}')
        })
}

pub(super) enum CaptionStep {
    Pending,
    Complete(&'static str),
    Refused,
}

/// Caption reassembly for exactly one attempt.
pub(super) struct CaptionAssembly {
    next_sequence: u32,
    open: bool,
    bytes: Vec<u8>,
}

impl CaptionAssembly {
    pub(super) fn new() -> Self {
        Self {
            next_sequence: 0,
            open: false,
            bytes: Vec::new(),
        }
    }

    /// Whether a caption was started but not ended.
    pub(super) fn is_partial(&self) -> bool {
        self.open
    }

    /// Accepts one fragment. Bounds and sequence are checked before copying,
    /// and bytes that cannot become a granted caption refuse immediately.
    /// Granted captions are valid UTF-8, so an exact byte match is too.
    pub(super) fn accept(
        &mut self,
        grant: &DisplayGrant<'_>,
        sequence: u32,
        utf8: &[u8],
        end: bool,
    ) -> CaptionStep {
        if sequence != self.next_sequence
            || sequence >= MAX_CAPTION_FRAGMENTS
            || utf8.len() > MAX_CAPTION_BYTES - self.bytes.len()
        {
            return CaptionStep::Refused;
        }
        self.next_sequence += 1;
        self.open = true;
        self.bytes.extend_from_slice(utf8);
        if !end {
            let possible = grant
                .captions
                .iter()
                .any(|caption| caption.as_bytes().starts_with(&self.bytes));
            return if possible {
                CaptionStep::Pending
            } else {
                CaptionStep::Refused
            };
        }
        let matched = grant
            .captions
            .iter()
            .copied()
            .find(|caption| caption.as_bytes() == self.bytes.as_slice());
        self.open = false;
        self.bytes.clear();
        matched.map_or(CaptionStep::Refused, CaptionStep::Complete)
    }
}
