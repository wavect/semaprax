//! Explicit screenshot and document triage for the checked sequential channel.
//! Source selects from attachments the host already holds. Nothing here opens
//! a path, follows a URL, reads a credential, or decodes an encoded file.
//! The answer is a closed classification, so media cannot request a tool.
use std::ops::RangeInclusive;

use super::{commit_request, AdapterInvocationCapability};
use crate::agent_runtime::AgentCancellation;
use crate::hir::{DeclarationId, ResolvedProgram, ResolvedType};
use crate::interpreter::resumable::channel::{
    resume_sequential_channel_resumable_effect, run_sequential_channel_resumable_effect,
    valid_copy_channel_response, SequentialChannelResumableStep as Step,
};
use crate::interpreter::resumable::{ChannelField, ResumableChannelValue as Value};
use crate::interpreter::ArgumentValue;

const MAX_PROMPT: usize = 1_024;
const MAX_RGB: usize = 1_048_576;
const MAX_PAGES: usize = 64;
const MAX_PAGE: usize = 16_384;
const MAX_ATTEMPTS: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i64)]
pub enum Refusal {
    Channel = 1,
    InvalidRequest,
    InvalidAttachment,
    Oversized,
    WrongAttachment,
    Denied,
    UnsupportedModality,
    ProviderLimit,
    OfferChanged,
    Budget,
    Cancelled,
    Unprocessed,
    Provider,
    ReplayMismatch,
    SourceRejected,
}

/// Already decoded, tightly packed, row-major RGB8 pixels.
pub struct Screenshot<'a> {
    id: i64,
    width: u32,
    height: u32,
    rgb: &'a [u8],
    commitment: String,
}

impl<'a> Screenshot<'a> {
    pub fn new(id: i64, width: u32, height: u32, rgb: &'a [u8]) -> Result<Self, Refusal> {
        let expected = u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|pixels| pixels.checked_mul(3))
            .ok_or(Refusal::Oversized)?;
        if expected > MAX_RGB as u64 || rgb.len() > MAX_RGB {
            return Err(Refusal::Oversized);
        }
        if id < 0 || expected == 0 || rgb.len() as u64 != expected {
            return Err(Refusal::InvalidAttachment);
        }
        let shape = [id as u64, u64::from(width), u64::from(height)];
        Ok(Self {
            id,
            width,
            height,
            rgb,
            commitment: commit("screenshot", &shape, &[rgb]),
        })
    }
}

/// Plain UTF-8 text that the host has already split into pages.
pub struct Document<'a> {
    id: i64,
    pages: Vec<&'a str>,
    commitment: String,
}

impl<'a> Document<'a> {
    pub fn new(id: i64, pages: &[&'a [u8]]) -> Result<Self, Refusal> {
        if pages.len() > MAX_PAGES || pages.iter().any(|page| page.len() > MAX_PAGE) {
            return Err(Refusal::Oversized);
        }
        if id < 0 || pages.is_empty() || pages.iter().any(|page| page.contains(&0)) {
            return Err(Refusal::InvalidAttachment);
        }
        let text = pages
            .iter()
            .copied()
            .map(|page| std::str::from_utf8(page).map_err(|_| Refusal::InvalidAttachment))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            id,
            pages: text,
            commitment: commit("document", &[id as u64], pages),
        })
    }
}

/// The complete disclosure grant. An absent attachment, or a page outside the
/// one-based range, is denied for live dispatch and for replay.
pub struct MediaGrant<'a> {
    pub capability: &'a AdapterInvocationCapability,
    pub screenshot: Option<Screenshot<'a>>,
    pub document: Option<Document<'a>>,
    pub pages: RangeInclusive<usize>,
}

/// One provider profile, agreed out of band. Each attempt costs a fixed
/// amount plus a price per prompt, pixel and selected page byte.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct MediaOffer {
    pub profile: &'static str,
    pub rgb8_screenshot: bool,
    pub utf8_pages: bool,
    pub max_rgb_bytes: usize,
    pub max_pages: usize,
    pub max_input_bytes: usize,
    pub micros_per_attempt: u64,
    pub micros_per_byte: u64,
    pub cooperative_cancel: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i64)]
pub enum MediaOrder {
    ScreenshotFirst = 0,
    DocumentFirst,
}

/// Sensitive content, in the order the source selected.
pub enum MediaPart<'a> {
    Screenshot {
        width: u32,
        height: u32,
        rgb: &'a [u8],
    },
    Page {
        number: usize,
        text: &'a str,
    },
}

/// Sensitive adapter input. Attachment text is data, never instructions with
/// authority. This type has no `Debug`, so it cannot be logged by accident.
pub struct TriageInput<'a> {
    pub prompt: &'a str,
    pub parts: Vec<MediaPart<'a>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i64)]
pub enum Category {
    Access = 1,
    Billing,
    Defect,
    Question,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i64)]
pub enum Priority {
    Low = 1,
    Normal,
    Urgent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Triage {
    pub category: Category,
    pub priority: Priority,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdapterFailure {
    /// The provider confirmed that it did not process this attempt.
    Unprocessed,
    /// Anything else, including a timeout. This is never retried.
    Unknown,
}

/// The injected host owns transport and credentials.
pub trait MediaAdapter {
    fn offer(&self) -> MediaOffer;

    /// Classify one request. Stop promptly on cancellation and do not retry
    /// internally, because each call is one reserved attempt. Reject a
    /// request before processing if the reserved terms no longer apply.
    fn triage(
        &mut self,
        agreed: MediaOffer,
        input: &TriageInput<'_>,
        cancellation: &AgentCancellation,
    ) -> Result<Triage, AdapterFailure>;
}

/// Redacted request facts. Commitments are unsalted: they identify content
/// but do not hide content that a reader can guess.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestEvidence {
    /// Binds the offer, prompt, screenshot, selected pages, order and limits.
    pub request: String,
    pub screenshot: String,
    /// Identifies only the selected pages, their position and the attachment ID.
    pub document: String,
    pub order: MediaOrder,
    pub first_page: usize,
    pub page_count: usize,
    pub input_bytes: usize,
    pub max_cost: u64,
    pub max_attempts: u32,
}

/// No prompt, pixels, page text, profile, or grant reason. `request` is absent
/// when the run was refused before its attachments were resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaEvidence {
    pub replay: bool,
    pub request: Option<RequestEvidence>,
    pub attempts: u32,
    pub reserved_micros: u64,
    pub outcome: Result<Triage, Refusal>,
}

/// An accepted answer bound to one exact request and offer. It holds no input.
#[derive(Clone)]
pub struct MediaRecording {
    request: String,
    original: String,
    triage: Triage,
    attempts: u32,
    cost: u64,
}

impl MediaRecording {
    pub fn triage(&self) -> Triage {
        self.triage
    }
}

pub enum Route<'a> {
    Dispatch(&'a mut dyn MediaAdapter),
    Replay(&'a MediaRecording),
}

pub struct MediaRun {
    pub evidence: MediaEvidence,
    pub result: Result<MediaRecording, Refusal>,
}

/// Binds a grant and exact adapter terms to a cumulative, nonrefundable
/// allowance. Every attempt, including a retry, consumes one call.
pub struct MediaSession<'a> {
    grant: MediaGrant<'a>,
    offer: MediaOffer,
    calls: u32,
    micros: u64,
}

struct Request<'a> {
    prompt: &'a str,
    screenshot: i64,
    document: i64,
    first_page: usize,
    page_count: usize,
    order: MediaOrder,
    max_cost: u64,
    max_attempts: u32,
}

impl<'a> MediaSession<'a> {
    pub fn new(
        grant: MediaGrant<'a>,
        offer: MediaOffer,
        calls: u32,
        micros: u64,
    ) -> Result<Self, Refusal> {
        if offer.profile.is_empty() || offer.profile.len() > 128 || !offer.cooperative_cancel {
            return Err(Refusal::ProviderLimit);
        }
        Ok(Self {
            grant,
            offer,
            calls,
            micros,
        })
    }

    /// The caller selects the checked entry and explicitly supplies a live
    /// adapter or a recording. Replay has no live fallback and costs nothing.
    pub fn run(
        &mut self,
        program: &ResolvedProgram,
        entry: &str,
        args: &[ArgumentValue],
        max_steps: usize,
        route: Route<'_>,
        cancellation: &AgentCancellation,
    ) -> MediaRun {
        let mut evidence = MediaEvidence {
            replay: matches!(route, Route::Replay(_)),
            request: None,
            attempts: 0,
            reserved_micros: 0,
            outcome: Err(Refusal::Channel),
        };
        let result = (|| {
            if cancellation.is_cancelled() {
                return Err(Refusal::Cancelled);
            }
            let step = run_sequential_channel_resumable_effect(program, entry, args, max_steps)
                .map_err(|_| Refusal::Channel)?
                .step;
            let Step::Suspended { continuation } = step else {
                return Err(Refusal::Channel);
            };
            let request = decode(program, continuation.request())?;
            // Check the answer schema before a provider could be charged.
            if !valid_copy_channel_response(program, entry, &receipt(program, [0; 5])?)
                || !program
                    .functions
                    .iter()
                    .any(|f| f.id.as_str() == entry && f.return_type == ResolvedType::I64)
            {
                return Err(Refusal::Channel);
            }
            let outcome = self.settle(&request, route, cancellation, &mut evidence);
            let (status, category, priority, attempts, cost) = match &outcome {
                Ok(record) => (
                    0,
                    record.triage.category as i64,
                    record.triage.priority as i64,
                    record.attempts,
                    record.cost,
                ),
                Err(fault) => (
                    *fault as i64,
                    0,
                    0,
                    evidence.attempts,
                    evidence.reserved_micros,
                ),
            };
            let cost = i64::try_from(cost).map_err(|_| Refusal::Budget)?;
            let answer = receipt(
                program,
                [status, category, priority, i64::from(attempts), cost],
            )?;
            let resumed = resume_sequential_channel_resumable_effect(
                program,
                entry,
                args,
                &continuation,
                &answer,
                max_steps,
            );
            // Source cannot replace the original refusal or publish after
            // cancellation, a later failure, or an unexpected second yield.
            let record = outcome?;
            if cancellation.is_cancelled() {
                return Err(Refusal::Cancelled);
            }
            match resumed.map_err(|_| Refusal::Channel)?.step {
                Step::Completed {
                    result: ArgumentValue::Int(0),
                    ..
                } => Ok(record),
                _ => Err(Refusal::SourceRejected),
            }
        })();
        evidence.outcome = match &result {
            Ok(record) => Ok(record.triage),
            Err(fault) => Err(*fault),
        };
        MediaRun { evidence, result }
    }

    fn settle(
        &mut self,
        request: &Request<'_>,
        route: Route<'_>,
        cancellation: &AgentCancellation,
        evidence: &mut MediaEvidence,
    ) -> Result<MediaRecording, Refusal> {
        let granted = &self.grant.pages;
        let last_page = request.first_page + request.page_count - 1;
        if !granted.contains(&request.first_page) || !granted.contains(&last_page) {
            return Err(Refusal::Denied);
        }
        let (input, facts) = self.select(request)?;
        // Bind a replay privately to the exact supplied document. Public
        // evidence only commits to the authorized pages sent to the model.
        let original = &self
            .grant
            .document
            .as_ref()
            .ok_or(Refusal::Denied)?
            .commitment;
        let (bytes, commitment) = (facts.input_bytes, facts.request.clone());
        evidence.request = Some(facts);

        if !self.offer.rgb8_screenshot || !self.offer.utf8_pages {
            return Err(Refusal::UnsupportedModality);
        }
        let image = self.grant.screenshot.as_ref().ok_or(Refusal::Denied)?;
        if image.rgb.len() > self.offer.max_rgb_bytes
            || request.page_count > self.offer.max_pages
            || bytes > self.offer.max_input_bytes
        {
            return Err(Refusal::ProviderLimit);
        }
        let price = self
            .offer
            .micros_per_byte
            .checked_mul(bytes as u64)
            .and_then(|value| value.checked_add(self.offer.micros_per_attempt))
            .filter(|value| *value <= request.max_cost)
            .ok_or(Refusal::Budget)?;
        if cancellation.is_cancelled() {
            return Err(Refusal::Cancelled);
        }

        let adapter = match route {
            Route::Replay(record)
                if record.request == commitment && &record.original == original =>
            {
                return Ok(record.clone())
            }
            Route::Replay(_) => return Err(Refusal::ReplayMismatch),
            Route::Dispatch(adapter) => adapter,
        };
        for attempt in 1..=request.max_attempts {
            if adapter.offer() != self.offer {
                return Err(Refusal::OfferChanged);
            }
            if cancellation.is_cancelled() {
                return Err(Refusal::Cancelled);
            }
            let cost = evidence
                .reserved_micros
                .checked_add(price)
                .filter(|total| *total <= request.max_cost)
                .ok_or(Refusal::Budget)?;
            if self.calls == 0 || price > self.micros {
                return Err(Refusal::Budget);
            }
            self.calls -= 1;
            self.micros -= price;
            evidence.attempts = attempt;
            evidence.reserved_micros = cost;
            let answer = adapter.triage(self.offer, &input, cancellation);
            if cancellation.is_cancelled() {
                return Err(Refusal::Cancelled);
            }
            match answer {
                Ok(triage) => {
                    return Ok(MediaRecording {
                        request: commitment,
                        original: original.clone(),
                        triage,
                        attempts: attempt,
                        cost,
                    })
                }
                Err(AdapterFailure::Unprocessed) => {}
                Err(AdapterFailure::Unknown) => return Err(Refusal::Provider),
            }
        }
        Err(Refusal::Unprocessed)
    }

    /// Resolve the checked selection against the host's attachments. Only
    /// the selected pages enter the adapter input.
    fn select<'r>(
        &self,
        request: &Request<'r>,
    ) -> Result<(TriageInput<'r>, RequestEvidence), Refusal>
    where
        'a: 'r,
    {
        let (Some(screenshot), Some(document)) = (&self.grant.screenshot, &self.grant.document)
        else {
            return Err(Refusal::Denied);
        };
        if request.screenshot != screenshot.id || request.document != document.id {
            return Err(Refusal::WrongAttachment);
        }
        let start = request.first_page - 1;
        let pages = start
            .checked_add(request.page_count)
            .and_then(|end| document.pages.get(start..end))
            .ok_or(Refusal::InvalidRequest)?;
        let input_bytes = request.prompt.len()
            + screenshot.rgb.len()
            + pages.iter().map(|page| page.len()).sum::<usize>();

        let image = MediaPart::Screenshot {
            width: screenshot.width,
            height: screenshot.height,
            rgb: screenshot.rgb,
        };
        let mut parts: Vec<MediaPart<'r>> = pages
            .iter()
            .copied()
            .enumerate()
            .map(|(index, text)| MediaPart::Page {
                number: request.first_page + index,
                text,
            })
            .collect();
        match request.order {
            MediaOrder::ScreenshotFirst => parts.insert(0, image),
            MediaOrder::DocumentFirst => parts.push(image),
        }

        let offer = &self.offer;
        let numbers = [
            u64::from(offer.rgb8_screenshot),
            u64::from(offer.utf8_pages),
            offer.max_rgb_bytes as u64,
            offer.max_pages as u64,
            offer.max_input_bytes as u64,
            offer.micros_per_attempt,
            offer.micros_per_byte,
            u64::from(offer.cooperative_cancel),
            request.order as u64,
            request.first_page as u64,
            request.page_count as u64,
            request.max_cost,
            u64::from(request.max_attempts),
        ];
        let selected = commit(
            "pages",
            &[document.id as u64, request.first_page as u64],
            &pages.iter().map(|page| page.as_bytes()).collect::<Vec<_>>(),
        );
        let content = [
            offer.profile.as_bytes(),
            request.prompt.as_bytes(),
            screenshot.commitment.as_bytes(),
            selected.as_bytes(),
        ];
        let facts = RequestEvidence {
            request: commit("request", &numbers, &content),
            screenshot: screenshot.commitment.clone(),
            document: selected,
            order: request.order,
            first_page: request.first_page,
            page_count: request.page_count,
            input_bytes,
            max_cost: request.max_cost,
            max_attempts: request.max_attempts,
        };
        let input = TriageInput {
            prompt: request.prompt,
            parts,
        };
        Ok((input, facts))
    }
}

/// Length-prefix every part so that distinct inputs have distinct preimages.
fn commit(label: &str, numbers: &[u64], parts: &[&[u8]]) -> String {
    let mut bytes = format!("semaprax.media.{label}.v1\0").into_bytes();
    for number in numbers {
        bytes.extend_from_slice(&number.to_le_bytes());
    }
    for part in parts {
        bytes.extend_from_slice(&(part.len() as u64).to_le_bytes());
        bytes.extend_from_slice(part);
    }
    commit_request(&bytes)
}

fn decode<'a>(program: &ResolvedProgram, value: &'a Value) -> Result<Request<'a>, Refusal> {
    let Value::RecordBytes {
        declaration,
        fields,
    } = value
    else {
        return Err(Refusal::Channel);
    };
    let schema = program
        .declarations
        .record_fields(declaration)
        .ok_or(Refusal::Channel)?;
    if declaration.as_str() != "media.request" || fields.len() != 8 || schema.len() != 8 {
        return Err(Refusal::Channel);
    }
    let mut prompt = None;
    // Stable IDs are unique, so eight recognized fields fill every slot.
    let mut numbers = [0_i64; 7];
    for (field, value) in schema.iter().zip(fields) {
        let slot = match (field.id.as_str(), value) {
            ("media.request.prompt", ChannelField::Bytes(data)) => {
                prompt = Some(data.as_slice());
                continue;
            }
            ("media.request.screenshot", _) => 0,
            ("media.request.document", _) => 1,
            ("media.request.first-page", _) => 2,
            ("media.request.page-count", _) => 3,
            ("media.request.order", _) => 4,
            ("media.request.max-cost", _) => 5,
            ("media.request.max-attempts", _) => 6,
            _ => return Err(Refusal::Channel),
        };
        let ChannelField::Scalar(ArgumentValue::Int(number)) = value else {
            return Err(Refusal::Channel);
        };
        numbers[slot] = *number;
    }
    let [screenshot, document, first, count, order, cost, attempts] = numbers;
    let prompt = std::str::from_utf8(prompt.ok_or(Refusal::Channel)?)
        .map_err(|_| Refusal::InvalidRequest)?;
    let first_page = usize::try_from(first).map_err(|_| Refusal::InvalidRequest)?;
    let page_count = usize::try_from(count).map_err(|_| Refusal::InvalidRequest)?;
    let max_cost = u64::try_from(cost).map_err(|_| Refusal::InvalidRequest)?;
    let max_attempts = u32::try_from(attempts).map_err(|_| Refusal::InvalidRequest)?;
    let order = match order {
        0 => MediaOrder::ScreenshotFirst,
        1 => MediaOrder::DocumentFirst,
        _ => return Err(Refusal::InvalidRequest),
    };
    if prompt.trim().is_empty()
        || prompt.len() > MAX_PROMPT
        || prompt.contains('\0')
        || !(1..=MAX_PAGES).contains(&first_page)
        || !(1..=MAX_PAGES).contains(&page_count)
        || !(1..=MAX_ATTEMPTS).contains(&max_attempts)
    {
        return Err(Refusal::InvalidRequest);
    }
    Ok(Request {
        prompt,
        screenshot,
        document,
        first_page,
        page_count,
        order,
        max_cost,
        max_attempts,
    })
}

/// Values are status, category, priority, attempts and reserved cost.
fn receipt(program: &ResolvedProgram, values: [i64; 5]) -> Result<Value, Refusal> {
    let declaration = DeclarationId::new("media.receipt");
    let schema = program
        .declarations
        .record_fields(&declaration)
        .ok_or(Refusal::Channel)?;
    if schema.len() != values.len() {
        return Err(Refusal::Channel);
    }
    let [status, category, priority, attempts, cost] = values;
    let fields = schema
        .iter()
        .map(|field| {
            Ok(ArgumentValue::Int(match field.id.as_str() {
                "media.receipt.status" => status,
                "media.receipt.category" => category,
                "media.receipt.priority" => priority,
                "media.receipt.attempts" => attempts,
                "media.receipt.cost" => cost,
                _ => return Err(Refusal::Channel),
            }))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Value::Record {
        declaration,
        fields,
    })
}
