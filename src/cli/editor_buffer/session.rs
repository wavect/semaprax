//! Single-writer stdin sketch session. State disappears when the pipe closes.
use super::create::{self, Proposal, MAX_INPUT};
use std::io::{BufRead, Read, Write};

const MAX_REQUESTS: usize = 64;
const MAX_HEADER: usize = 128;

fn number(text: &str) -> Option<usize> {
    if text.bytes().all(|b| b.is_ascii_digit()) {
        text.parse().ok()
    } else {
        None
    }
}

fn line(reader: &mut impl BufRead) -> Result<Option<String>, u8> {
    let mut line = String::new();
    if reader
        .take(MAX_HEADER as u64 + 1)
        .read_line(&mut line)
        .map_err(|_| 1u8)?
        == 0
    {
        return Ok(None);
    }
    if line.len() > MAX_HEADER || line.pop() != Some('\n') || !line.is_ascii() {
        return Err(1);
    }
    Ok(Some(line))
}

fn body(reader: &mut impl Read, len: &str) -> Result<String, u8> {
    let size = number(len)
        .filter(|n| *n <= MAX_INPUT as usize)
        .ok_or(1u8)?;
    let mut buf = vec![0; size];
    reader.read_exact(&mut buf).map_err(|_| 1u8)?;
    String::from_utf8(buf).map_err(|_| 1)
}

struct Session {
    source: String,
    generation: usize,
    proposal: Option<Proposal>,
}

impl Session {
    fn request(
        &mut self,
        header: &str,
        reader: &mut impl Read,
        budget: usize,
    ) -> Result<String, u8> {
        let fields: Vec<_> = header.split(' ').collect();
        let kind = fields[0];
        // Consume a complete edit even on a stale generation, so its body
        // cannot be interpreted as the next command.
        let replacement = match fields.as_slice() {
            ["edit", _, _, _, len] => Some(body(reader, len)?),
            ["accept", _, _] | ["read", _] => None,
            _ => return Err(1),
        };
        if number(fields[1]).ok_or(1u8)? != self.generation {
            return Ok("stale\n".into());
        }
        let candidate = match kind {
            "read" => return Ok(format!("{}\n{}", self.source.len(), self.source)),
            "accept" => match &self.proposal {
                Some(p) if p.digest == fields[2] => match &p.candidate {
                    Some(text) => text.clone(),
                    None => return Ok("none\n".into()),
                },
                Some(_) => return Ok("stale\n".into()),
                None => return Ok("none\n".into()),
            },
            _ => {
                let start = number(fields[2]).ok_or(1u8)?;
                let end = number(fields[3]).ok_or(1u8)?;
                let text = replacement.ok_or(1u8)?;
                if self.source.get(start..end).is_none()
                    || self.source.len() - (end - start) + text.len() > MAX_INPUT as usize
                {
                    return Ok("range\n".into());
                }
                let mut next = self.source.clone();
                next.replace_range(start..end, &text);
                next
            }
        };
        let count = match create::checked_batch(&candidate, true) {
            Err(member) => return Ok(format!("invalid {member}\n")),
            Ok((_, count)) => count,
        };
        let reply = format!("ok {} {count}\n", self.generation + 1);
        if reply.len() <= budget {
            self.generation += 1;
            self.source = candidate;
            self.proposal = None;
        }
        Ok(reply)
    }
}

fn send(out: &mut impl Write, bytes: &[u8]) -> Result<(), u8> {
    out.write_all(bytes)
        .and_then(|_| out.flush())
        .map_err(|_| 1)
}

pub(super) fn run(args: &[String]) -> Result<(), u8> {
    let [limit] = args else { return Err(2) };
    let budget = number(limit)
        .filter(|n| (1..=super::MAX_REPORT).contains(n))
        .ok_or(2u8)?;
    let mut input = std::io::stdin().lock();
    let mut out = std::io::stdout().lock();
    let length = line(&mut input)?.ok_or(1u8)?;
    let source = body(&mut input, &length)?;
    let proposal = create::proposal(&source)?;
    let mut opening = serde_json::to_vec(&proposal.report).map_err(|_| 1u8)?;
    opening.push(b'\n');
    if opening.len() > budget {
        return Err(1);
    }
    send(&mut out, &opening)?;
    let mut state = Session {
        source,
        generation: 0,
        proposal: Some(proposal),
    };
    for _ in 0..MAX_REQUESTS {
        let Some(header) = line(&mut input)? else {
            return Ok(());
        };
        let reply = state.request(&header, &mut input, budget)?;
        // Every admitted opening is longer than this refusal.
        send(
            &mut out,
            if reply.len() > budget {
                b"limit\n"
            } else {
                reply.as_bytes()
            },
        )?;
    }
    if line(&mut input)?.is_some() {
        return Err(1);
    }
    Ok(())
}
