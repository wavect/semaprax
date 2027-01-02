//! Explicit, one-utterance speech dispatch for the checked sequential channel.
//! The caller owns transport and playback. Only the receipt crosses back
//! through the channel. The host gets PCM after source acceptance.
use super::{commit_request, AdapterInvocationCapability};
use crate::agent_runtime::AgentCancellation;
use crate::hir::{DeclarationId, ResolvedProgram, ResolvedType};
use crate::interpreter::resumable::channel::{
    resume_sequential_channel_resumable_effect, run_sequential_channel_resumable_effect,
    valid_copy_channel_response, SequentialChannelResumableStep as Step,
};
use crate::interpreter::resumable::{ChannelField, ResumableChannelValue as Value};
use crate::interpreter::ArgumentValue;

const RATE: i64 = 16_000;
const MAX_PCM: usize = 65_536;
const MAX_TEXT: usize = 1_024;

/// One provider profile and one voice, agreed out of band. Price is fixed
/// per UTF-8 input byte. The only supported encoding is signed LE PCM16 mono.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SpeechOffer {
    pub profile: &'static str,
    pub voice: i64,
    pub rate: u32,
    pub channels: u8,
    pub bits: u8,
    pub max_text_bytes: usize,
    pub max_pcm_bytes: usize,
    pub micros_per_byte: u64,
    pub cooperative_cancel: bool,
}

/// A capability declaration is metadata only. The injected host supplies
/// the actual implementation, credentials (if any), and explicit grant.
pub trait SpeechAdapter {
    fn offer(&self) -> SpeechOffer;

    /// Produce signed PCM16 in chunks. No endpoint, path or credentials
    /// come from the request. Stop promptly on cancellation or sink refusal.
    fn synthesize(
        &mut self,
        text: &str,
        agreed: SpeechOffer,
        output: &mut PcmSink<'_>,
    ) -> Result<(), AdapterFailure>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AdapterFailure;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i64)]
pub enum Refusal {
    Channel = 1,
    InvalidRequest,
    Unsupported,
    Budget,
    Cancelled,
    Provider,
    OutputLimit,
    InvalidPcm,
    ReplayMismatch,
    SourceRejected,
}

/// No instruction, PCM, voice, provider, or capability labels in usage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpeechUsage {
    pub dispatched: bool,
    pub replay: bool,
    pub text_bytes: usize,
    pub reserved_micros: u64,
    pub pcm_bytes: usize,
}

/// Sensitive in-memory material. This is separate from the redacted usage.
/// Its private fields bind successful PCM to one exact request and offer.
pub struct SpeechRecording {
    offer: SpeechOffer,
    request: RequestKey,
    pcm: Vec<u8>,
}

impl SpeechRecording {
    pub fn pcm(&self) -> &[u8] {
        &self.pcm
    }
}

pub enum Route<'a> {
    Dispatch(&'a mut dyn SpeechAdapter),
    Replay(&'a SpeechRecording),
}

pub struct SpeechRun {
    pub usage: SpeechUsage,
    pub result: Result<SpeechRecording, Refusal>,
}

/// The sink retains the first refusal even if an adapter ignores it.
pub struct PcmSink<'a> {
    cancellation: &'a AgentCancellation,
    limit: usize,
    pcm: Vec<u8>,
    fault: Option<Refusal>,
}

impl PcmSink<'_> {
    pub fn cancelled(&self) -> bool {
        self.cancellation.is_cancelled()
    }

    pub fn remaining(&self) -> usize {
        self.limit - self.pcm.len()
    }

    pub fn push(&mut self, bytes: &[u8]) -> Result<(), Refusal> {
        if let Some(fault) = self.fault {
            return Err(fault);
        }
        let fault = if self.cancelled() {
            Refusal::Cancelled
        } else if bytes.len() > self.remaining() {
            Refusal::OutputLimit
        } else {
            self.pcm.extend_from_slice(bytes);
            return Ok(());
        };
        self.fault = Some(fault);
        Err(fault)
    }
}

/// A host-created session binds a voice and exact adapter terms to a
/// cumulative, nonrefundable call and cost allowance. No automatic retries.
pub struct SpeechSession<'a> {
    _capability: &'a AdapterInvocationCapability,
    offer: SpeechOffer,
    calls: u32,
    micros: u64,
}

#[derive(PartialEq, Eq)]
struct RequestKey {
    text_commitment: String,
    voice: i64,
    max_bytes: usize,
    max_cost: u64,
}

struct Request<'a> {
    text: &'a str,
    key: RequestKey,
}

impl<'a> SpeechSession<'a> {
    pub fn new(
        capability: &'a AdapterInvocationCapability,
        offer: SpeechOffer,
        calls: u32,
        micros: u64,
    ) -> Result<Self, Refusal> {
        if offer.profile.is_empty()
            || offer.profile.len() > 128
            || offer.voice < 0
            || !offer.cooperative_cancel
            || i64::from(offer.rate) != RATE
            || offer.channels != 1
            || offer.bits != 16
            || !(1..=MAX_TEXT).contains(&offer.max_text_bytes)
            || !(2..=MAX_PCM).contains(&offer.max_pcm_bytes)
        {
            return Err(Refusal::Unsupported);
        }
        Ok(Self {
            _capability: capability,
            offer,
            calls,
            micros,
        })
    }

    /// The caller selects the checked entry and explicitly grants a live
    /// adapter or a recording. Replay has no live fallback and costs nothing.
    pub fn run(
        &mut self,
        program: &ResolvedProgram,
        entry: &str,
        args: &[ArgumentValue],
        max_steps: usize,
        route: Route<'_>,
        cancellation: &AgentCancellation,
    ) -> SpeechRun {
        let mut usage = SpeechUsage {
            replay: matches!(route, Route::Replay(_)),
            ..SpeechUsage::default()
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
            // Check the *answer* schema before a provider could be charged.
            let empty = receipt(program, 0, 0, 0)?;
            if !valid_copy_channel_response(program, entry, &empty)
                || !program
                    .functions
                    .iter()
                    .any(|f| f.id.as_str() == entry && f.return_type == ResolvedType::I64)
            {
                return Err(Refusal::Channel);
            }
            let outcome = self.render(request, route, cancellation, &mut usage);
            let (status, frames, cost) = match &outcome {
                Ok((record, cost)) => (0, record.pcm.len() / 2, *cost),
                Err(fault) => (*fault as i64, 0, usage.reserved_micros),
            };
            let answer = receipt(program, status, frames, cost)?;
            let resumed = resume_sequential_channel_resumable_effect(
                program,
                entry,
                args,
                &continuation,
                &answer,
                max_steps,
            );
            // Later failure or an unexpected second yield cannot publish PCM
            // or replace the original adapter refusal.
            let (record, _) = outcome?;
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
        SpeechRun { usage, result }
    }

    fn render(
        &mut self,
        request: Request<'_>,
        route: Route<'_>,
        cancellation: &AgentCancellation,
        usage: &mut SpeechUsage,
    ) -> Result<(SpeechRecording, u64), Refusal> {
        let Request { text, key } = request;
        usage.text_bytes = text.len();
        if key.voice != self.offer.voice || text.len() > self.offer.max_text_bytes {
            return Err(Refusal::Unsupported);
        }
        let price = self
            .offer
            .micros_per_byte
            .checked_mul(text.len() as u64)
            .filter(|value| *value <= key.max_cost)
            .ok_or(Refusal::Budget)?;
        let limit = self.offer.max_pcm_bytes.min(key.max_bytes);
        if cancellation.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        let pcm = match route {
            Route::Replay(record) => {
                if record.offer != self.offer || record.request != key {
                    return Err(Refusal::ReplayMismatch);
                }
                record.pcm.clone()
            }
            Route::Dispatch(adapter) => {
                if self.calls == 0 || price > self.micros {
                    return Err(Refusal::Budget);
                }
                if adapter.offer() != self.offer {
                    return Err(Refusal::Unsupported);
                }
                if cancellation.is_cancelled() {
                    return Err(Refusal::Cancelled);
                }
                self.calls -= 1;
                self.micros -= price;
                usage.reserved_micros = price;
                usage.dispatched = true;
                let mut sink = PcmSink {
                    cancellation,
                    limit,
                    pcm: Vec::with_capacity(limit),
                    fault: None,
                };
                let result = adapter.synthesize(text, self.offer, &mut sink);
                usage.pcm_bytes = sink.pcm.len();
                if let Some(fault) = sink.fault {
                    return Err(fault);
                }
                if cancellation.is_cancelled() {
                    return Err(Refusal::Cancelled);
                }
                result.map_err(|_| Refusal::Provider)?;
                sink.pcm
            }
        };
        usage.pcm_bytes = pcm.len();
        if pcm.len() > limit {
            return Err(Refusal::OutputLimit);
        }
        if pcm.is_empty() || pcm.len() % 2 != 0 {
            return Err(Refusal::InvalidPcm);
        }
        Ok((
            SpeechRecording {
                offer: self.offer,
                request: key,
                pcm,
            },
            price,
        ))
    }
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
    if declaration.as_str() != "speech.request" || fields.len() != 4 || schema.len() != 4 {
        return Err(Refusal::Channel);
    }
    let (mut text, mut voice, mut bytes, mut cost) = (None, None, None, None);
    for (field, value) in schema.iter().zip(fields) {
        match (field.id.as_str(), value) {
            ("speech.request.text", ChannelField::Bytes(data)) => text = Some(data.as_slice()),
            ("speech.request.voice", ChannelField::Scalar(ArgumentValue::Int(n))) => {
                voice = Some(*n)
            }
            ("speech.request.max-bytes", ChannelField::Scalar(ArgumentValue::Int(n))) => {
                bytes = Some(*n)
            }
            ("speech.request.max-cost", ChannelField::Scalar(ArgumentValue::Int(n))) => {
                cost = Some(*n)
            }
            _ => return Err(Refusal::Channel),
        }
    }
    let text =
        std::str::from_utf8(text.ok_or(Refusal::Channel)?).map_err(|_| Refusal::InvalidRequest)?;
    let max_bytes =
        usize::try_from(bytes.ok_or(Refusal::Channel)?).map_err(|_| Refusal::InvalidRequest)?;
    let max_cost =
        u64::try_from(cost.ok_or(Refusal::Channel)?).map_err(|_| Refusal::InvalidRequest)?;
    if text.trim().is_empty()
        || text.len() > MAX_TEXT
        || text.contains('\0')
        || !(2..=MAX_PCM).contains(&max_bytes)
    {
        return Err(Refusal::InvalidRequest);
    }
    Ok(Request {
        text,
        key: RequestKey {
            text_commitment: commit_request(text.as_bytes()),
            voice: voice.ok_or(Refusal::Channel)?,
            max_bytes,
            max_cost,
        },
    })
}

fn receipt(
    program: &ResolvedProgram,
    status: i64,
    frames: usize,
    cost: u64,
) -> Result<Value, Refusal> {
    let declaration = DeclarationId::new("speech.receipt");
    let schema = program
        .declarations
        .record_fields(&declaration)
        .ok_or(Refusal::Channel)?;
    if schema.len() != 4 {
        return Err(Refusal::Channel);
    }
    let fields = schema
        .iter()
        .map(|field| {
            let value = match field.id.as_str() {
                "speech.receipt.status" => status,
                "speech.receipt.frames" => frames as i64,
                "speech.receipt.rate" => RATE,
                "speech.receipt.cost" => i64::try_from(cost).map_err(|_| Refusal::Budget)?,
                _ => return Err(Refusal::Channel),
            };
            Ok(ArgumentValue::Int(value))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Value::Record {
        declaration,
        fields,
    })
}
