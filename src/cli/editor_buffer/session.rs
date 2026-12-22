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

struct Edit {
    start: usize,
    end: usize,
    text: String,
}

fn edit(reader: &mut impl Read, fields: &[&str], remaining: &mut usize) -> Result<Edit, u8> {
    let [start, end, len] = fields else {
        return Err(1);
    };
    let start = number(start).ok_or(1u8)?;
    let end = number(end).ok_or(1u8)?;
    *remaining = remaining.checked_sub(number(len).ok_or(1u8)?).ok_or(1u8)?;
    Ok(Edit {
        start,
        end,
        text: body(reader, len)?,
    })
}

enum Action<'a> {
    Read,
    Stats,
    Accept(&'a str),
    Replace(Vec<Edit>),
}

fn parse<'a>(header: &'a str, reader: &mut impl BufRead) -> Result<(usize, Action<'a>), u8> {
    let fields: Vec<_> = header.split(' ').collect();
    let mut remaining = MAX_INPUT as usize;
    let generation = fields.get(1).and_then(|s| number(s)).ok_or(1u8)?;
    // Always consume a framed request before comparing revisions. A stale
    // body must never become a command, even after an invalid first range.
    let action = match fields.as_slice() {
        ["read", _] => Action::Read,
        ["stats", _] => Action::Stats,
        ["accept", _, digest] => Action::Accept(digest),
        ["edit", _, args @ ..] => Action::Replace(vec![edit(reader, args, &mut remaining)?]),
        ["patch", _, count] => {
            let count = number(count).filter(|n| (1..=64).contains(n)).ok_or(1u8)?;
            let mut edits = Vec::with_capacity(count);
            for _ in 0..count {
                let header = line(reader)?.ok_or(1u8)?;
                edits.push(edit(
                    reader,
                    &header.split(' ').collect::<Vec<_>>(),
                    &mut remaining,
                )?);
            }
            Action::Replace(edits)
        }
        _ => return Err(1),
    };
    Ok((generation, action))
}

fn apply(source: &str, edits: Vec<Edit>) -> Option<String> {
    let mut result = String::new();
    let mut cursor = 0;
    let mut previous = None;
    for edit in edits {
        if previous == Some(edit.start) || source.get(edit.start..edit.end).is_none() {
            return None;
        }
        result.push_str(source.get(cursor..edit.start)?);
        result.push_str(&edit.text);
        previous = Some(edit.start);
        cursor = edit.end;
    }
    result.push_str(source.get(cursor..)?);
    (result.len() <= MAX_INPUT as usize).then_some(result)
}

struct Session {
    source: String,
    generation: usize,
    proposal: Option<Proposal>,
    incremental: bool,
    work: create::BatchWork,
}

impl Session {
    fn request(
        &mut self,
        header: &str,
        reader: &mut impl BufRead,
        budget: usize,
    ) -> Result<String, u8> {
        let (generation, action) = parse(header, reader)?;
        if generation != self.generation {
            return Ok("stale\n".into());
        }
        let candidate = match action {
            Action::Read => return Ok(format!("{}\n{}", self.source.len(), self.source)),
            Action::Stats => {
                let (checked, reused) = self.work.counts();
                return Ok(format!("checked {checked} reused {reused}\n"));
            }
            Action::Accept(digest) => match &self.proposal {
                Some(p) if p.digest == digest => match &p.candidate {
                    Some(text) => text.clone(),
                    None => return Ok("none\n".into()),
                },
                Some(_) => return Ok("stale\n".into()),
                None => return Ok("none\n".into()),
            },
            Action::Replace(edits) => match apply(&self.source, edits) {
                Some(next) => next,
                None => return Ok("range\n".into()),
            },
        };
        let work = match self.work.check(&self.source, &candidate, self.incremental) {
            Err(member) => return Ok(format!("invalid {member}\n")),
            Ok(work) => work,
        };
        let (checked, reused) = work.counts();
        let reply = format!("ok {} {}\n", self.generation + 1, checked + reused);
        if reply.len() <= budget {
            self.generation += 1;
            self.source = candidate;
            self.proposal = None;
            self.work = work;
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
    let (limit, incremental) = match args {
        [limit] => (limit, false),
        [limit, flag] if flag == "--incremental" => (limit, true),
        _ => return Err(2),
    };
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
        incremental,
        work: proposal.work.clone(),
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
