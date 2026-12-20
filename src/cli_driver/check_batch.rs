//! Independent in-memory standalone checks sharing only process initialization.
use semaprax::diagnostic::Severity;
use semaprax::{graph, hir, parse};
use sha2::{Digest, Sha256};
use std::fmt::{self, Write as _};
use std::io::{self, Read as _, Write as _};

const REQUEST: usize = 1 << 20;
const SOURCE: usize = 256 << 10;
const RESPONSE: usize = 4 << 20;
const ITEMS: usize = 32;

// No prefix reaches stdout on a compiler or envelope budget refusal.
#[derive(Default)]
struct Response(String);

impl fmt::Write for Response {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if s.len() > RESPONSE - self.0.len() {
            return Err(fmt::Error);
        }
        self.0.push_str(s);
        Ok(())
    }
}

fn render(sources: &[String]) -> Result<(Response, bool), fmt::Error> {
    let mut out = Response::default();
    out.write_str(r#"{"schema":"semaprax.check-batch.v1","items":["#)?;
    let mut failed = false;
    for (index, source) in sources.iter().enumerate() {
        if index != 0 {
            out.write_char(',')?;
        }
        let hash = semaprax::digest_hex::LowerHex(Sha256::digest(source.as_bytes()));
        write!(
            out,
            r#"{{"index":{index},"source":"sha256:{hash:x}","rows":["#
        )?;
        let (program, diagnostics) = match parse(source, "probe.spx") {
            Ok(program) => {
                let diagnostics = hir::analyze(&program).diagnostics;
                (Some(program), diagnostics)
            }
            Err(error) => (None, vec![error]),
        };
        let rejected = diagnostics.iter().any(|d| d.severity == Severity::Error);
        for (i, diagnostic) in diagnostics.iter().enumerate() {
            if i != 0 {
                out.write_char(',')?;
            }
            diagnostic.write_json(&mut out)?;
        }
        let verified = program.as_ref().filter(|_| !rejected);
        if let Some(program) = verified {
            if !diagnostics.is_empty() {
                out.write_char(',')?;
            }
            write!(
                out,
                r#"{{"status":"verified","path":"probe.spx","revision":"{}"}}"#,
                graph::revision(program)
            )?;
        } else {
            failed = true;
        }
        write!(out, r#"],"exit":{}}}"#, u8::from(verified.is_none()))?;
    }
    out.write_str("]}\n")?;
    Ok((out, failed))
}

pub(super) fn run(args: &[String]) -> Result<(), u8> {
    let invalid = || {
        eprintln!(
            "check --batch-json expects only a bounded array of 1..32 source strings on stdin"
        );
        2
    };
    if !args.is_empty() {
        return Err(invalid());
    }
    let mut request = Vec::new();
    io::stdin()
        .lock()
        .take(REQUEST as u64 + 1)
        .read_to_end(&mut request)
        .map_err(|_| invalid())?;
    if request.len() > REQUEST {
        return Err(invalid());
    }
    let sources: Vec<String> = serde_json::from_slice(&request).map_err(|_| invalid())?;
    if !(1..=ITEMS).contains(&sources.len()) || sources.iter().any(|s| s.len() > SOURCE) {
        return Err(invalid());
    }
    let (response, failed) = render(&sources).map_err(|_| {
        eprintln!("check --batch-json response exceeds {RESPONSE} bytes");
        2
    })?;
    io::stdout()
        .lock()
        .write_all(response.0.as_bytes())
        .map_err(|_| {
            eprintln!("check --batch-json could not write response");
            2
        })?;
    if failed {
        Err(1)
    } else {
        Ok(())
    }
}
