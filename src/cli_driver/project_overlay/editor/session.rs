//! Hold the selected Project open across editor queries. All retained state
//! belongs to one authenticated snapshot and dies before a reopen.
use super::super::{parse_request, same};
use super::{
    analyze, bounded, digest, project, rejected, render, verified, Diagnostic, ProjectRevision,
    Request, LIMIT, WIDE_LIMIT,
};
use project::{ProjectFrontendCache, ProjectFrontendSource, ProjectSnapshot};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{self, BufRead, Read, Write};
use std::path::Path;
use std::rc::Rc;

const TURNS: usize = 64;

enum Query {
    Base(Option<String>),
    Reopen,
    Overlay(Request, Option<String>),
    Invalid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Poll {
    op: String,
    #[serde(default)]
    if_revision: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Conditional {
    op: String,
    if_revision: String,
    request: Request,
}

fn parse(line: &[u8], wide: bool) -> Query {
    let Ok(value) = serde_json::from_slice::<Value>(line) else {
        return Query::Invalid;
    };
    if !value.is_object() {
        return Query::Invalid;
    }
    if value.get("op").is_none() {
        return match parse_request(line, wide) {
            Ok(req) => Query::Overlay(req, None),
            Err(_) => Query::Invalid,
        };
    }
    if wide && value["op"] == "overlay" {
        // Check the typed envelope first so repeated keys cannot disappear
        // during reserialization of the nested request.
        if let Ok(req) = serde_json::from_slice::<Conditional>(line) {
            if req.op == "overlay"
                && digest(&req.if_revision)
                && parse_request(value["request"].to_string().as_bytes(), true).is_ok()
            {
                return Query::Overlay(req.request, Some(req.if_revision));
            }
        }
        return Query::Invalid;
    }
    let Ok(poll) = serde_json::from_slice::<Poll>(line) else {
        return Query::Invalid;
    };
    match (poll.op.as_str(), poll.if_revision) {
        ("reopen", None) if value.get("if_revision").is_none() => Query::Reopen,
        ("base", None) if value.get("if_revision").is_none() => Query::Base(None),
        ("base", Some(previous)) if digest(&previous) => Query::Base(Some(previous)),
        _ => Query::Invalid,
    }
}

struct Reply {
    bytes: Rc<Vec<u8>>,
    failed: bool,
}

fn refusal(reason: &str) -> Reply {
    let value =
        json!({"schema":"semaprax.editor-project-session.v1","status":"refused","reason":reason});
    Reply {
        bytes: Rc::new(format!("{value}\n").into_bytes()),
        failed: true,
    }
}

#[derive(Default)]
struct Retained {
    contracts: bool,
    full: Option<Rc<Vec<u8>>>,
    unchanged: Option<Rc<Vec<u8>>>,
    cache: Option<ProjectFrontendCache>,
}

impl Retained {
    fn disk(
        &mut self,
        base: &ProjectRevision,
        previous: Option<&str>,
        wide: bool,
    ) -> Option<Reply> {
        let hit = previous == Some(base.project_revision());
        if let Some(bytes) = if hit { &self.unchanged } else { &self.full } {
            return Some(Reply {
                bytes: Rc::clone(bytes),
                failed: false,
            });
        }
        let mut report = analyze(base, None, previous, wide, self.contracts)?;
        let bytes = Rc::new(render(&report, wide)?);
        if hit {
            self.unchanged = Some(Rc::clone(&bytes));
        } else {
            self.full = Some(Rc::clone(&bytes));
            // The complete verified index has already passed admission. Keep
            // the conditional response too, without constructing it again.
            report["status"] = json!("unchanged");
            report["sources"] = json!([]);
            report["projection"] = Value::Null;
            self.unchanged = Some(Rc::new(render(&report, wide)?));
        }
        Some(Reply {
            bytes,
            failed: false,
        })
    }

    fn overlay(
        &mut self,
        base: &ProjectRevision,
        request: &Request,
        previous: Option<&str>,
        wide: bool,
    ) -> Option<Reply> {
        let revision = base.project_revision();
        if request.base_revision != revision {
            return Some(refusal("stale_base"));
        }
        let manifest = base.manifest();
        let disk = bounded(
            base.sources()
                .iter()
                .map(|s| (s.path(), s.source()))
                .collect(),
            wide,
        )?;
        if disk.len() != manifest.sources().len()
            || disk
                .iter()
                .any(|(path, _)| !manifest.sources().iter().any(|s| s == path))
        {
            return None;
        }
        // Every request contains ALL unsaved buffers. Never start from the
        // previous overlay, even if its frontend is useful for compilation.
        let mut candidate = disk.clone();
        for row in &request.overlays {
            if manifest.law_sources().contains(&row.path) {
                return Some(refusal("not_authored_source"));
            }
            let Ok(slot) = candidate.binary_search_by_key(&row.path.as_str(), |s| s.0) else {
                return Some(refusal("not_authored_source"));
            };
            candidate[slot].1 = &row.source;
        }
        let candidate = bounded(candidate, wide)?;
        if candidate == disk {
            return self.disk(base, previous, wide);
        }
        let inputs = |rows: &[(&str, &str)]| {
            rows.iter()
                .map(|(path, source)| ProjectFrontendSource::new(path, source))
                .collect::<Result<Vec<_>, _>>()
                .ok()
        };
        if self.cache.is_none() {
            let mut cache = ProjectFrontendCache::new_with_semantic_cache();
            let seed = cache.build(manifest, &inputs(&disk)?).ok()?;
            if !same(base, seed.revision()) {
                return None;
            }
            self.cache = Some(cache);
        }
        let staged = self
            .cache
            .as_ref()?
            .staged_build(manifest, &inputs(&candidate)?);
        match staged {
            Ok((cache, build)) => {
                let next = build.revision();
                let report = verified(
                    next,
                    &candidate,
                    revision,
                    previous == Some(next.project_revision()),
                    wide,
                    self.contracts,
                )?;
                let bytes = Rc::new(render(&report, wide)?);
                self.cache = Some(cache);
                Some(Reply {
                    bytes,
                    failed: false,
                })
            }
            Err(errors) => {
                let report = rejected(&errors, &candidate, revision, wide)?;
                Some(Reply {
                    bytes: Rc::new(render(&report, wide)?),
                    failed: true,
                })
            }
        }
    }

    fn answer(&mut self, base: &ProjectRevision, query: &Query, wide: bool) -> Reply {
        match query {
            Query::Invalid => Some(refusal("invalid_request")),
            Query::Base(previous) => self.disk(base, previous.as_deref(), wide),
            Query::Reopen => self.disk(base, None, wide),
            Query::Overlay(request, previous) => {
                self.overlay(base, request, previous.as_deref(), wide)
            }
        }
        .unwrap_or_else(|| refusal("snapshot_unavailable"))
    }
}

struct Wire {
    contracts: bool,
    wide: bool,
    input: usize,
    output: usize,
    turns: usize,
    failed: bool,
}

fn transport(reason: &str) -> u8 {
    eprintln!("editor project session refused {reason}");
    2
}

impl Wire {
    fn read(&mut self) -> Result<Option<Query>, u8> {
        let limit = if self.wide { WIDE_LIMIT } else { LIMIT };
        let mut line = Vec::new();
        let n = io::stdin()
            .lock()
            .take((self.input.min(limit) + 1) as u64)
            .read_until(b'\n', &mut line)
            .map_err(|_| transport("input_error"))?;
        if n == 0 {
            if self.turns == 0 {
                return Err(transport("missing_frame"));
            }
            return Ok(None);
        }
        if n > self.input || n > limit || self.turns >= TURNS {
            return Err(transport("input_limit"));
        }
        if line.pop() != Some(b'\n') || line.contains(&b'\r') {
            return Err(transport("expected_lf"));
        }
        self.turns += 1;
        self.input -= n;
        Ok(Some(parse(&line, self.wide)))
    }
    fn send(&mut self, reply: Reply) -> Result<(), u8> {
        if reply.bytes.len() > self.output {
            return Err(transport("output_limit"));
        }
        self.output -= reply.bytes.len();
        self.failed |= reply.failed;
        let mut out = io::stdout().lock();
        out.write_all(&reply.bytes)
            .and_then(|_| out.flush())
            .map_err(|_| 1)
    }
}

enum Stop {
    Eof,
    Reopen,
    Transport(u8),
    Invalidated,
}

fn serve(
    snapshot: &mut ProjectSnapshot,
    wire: &mut Wire,
    mut query: Query,
) -> Result<Stop, Vec<Diagnostic>> {
    snapshot.check()?;
    let mut retained = Retained {
        contracts: wire.contracts,
        ..Default::default()
    };
    loop {
        // A post-operation check is mandatory even for a byte-for-byte hit.
        // On drift the reply is discarded before any write, and all retained
        // bytes and the private cache are dropped together.
        let reply = snapshot
            .with_authenticated_request(|base| Ok(retained.answer(base, &query, wire.wide)))?;
        if let Err(code) = wire.send(reply) {
            return Ok(Stop::Transport(code));
        }
        query = match wire.read() {
            Ok(Some(Query::Reopen)) => return Ok(Stop::Reopen),
            Ok(Some(next)) => next,
            Ok(None) => return Ok(Stop::Eof),
            Err(code) => return Ok(Stop::Transport(code)),
        };
    }
}

pub(super) fn run(manifest: &Path, wide: bool, contracts: bool) -> Result<(), u8> {
    let limit = if wide { WIDE_LIMIT } else { LIMIT };
    let mut wire = Wire {
        contracts,
        wide,
        input: 8 * limit,
        output: 16 * limit,
        turns: 0,
        failed: false,
    };
    let Some(mut first) = wire.read()? else {
        return Err(2);
    };
    loop {
        let mut stop = Stop::Invalidated;
        let held = project::with_authenticated_project(manifest, |snapshot| {
            stop = serve(snapshot, &mut wire, first)?;
            Ok(())
        });
        match stop {
            Stop::Transport(code) => return Err(code),
            Stop::Eof => {
                return if held.is_err() || wire.failed {
                    Err(1)
                } else {
                    Ok(())
                }
            }
            Stop::Reopen => {
                // An explicit reopen discards the old authority, even when
                // its final recheck failed. Only a fresh loader can reply.
                first = Query::Reopen;
            }
            Stop::Invalidated => {
                wire.send(refusal("authentication_failed"))?;
                loop {
                    match wire.read()? {
                        Some(Query::Reopen) => {
                            first = Query::Reopen;
                            break;
                        }
                        Some(_) => wire.send(refusal("reopen_required"))?,
                        None => return Err(1),
                    }
                }
            }
        }
    }
}
