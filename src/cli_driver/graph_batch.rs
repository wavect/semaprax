//! Independent checked graphs in one process. No path or project lookup.
use semaprax::{digest_hex::LowerHex, graph, parse, verify};
use serde::de::{Deserializer as _, Error as _, SeqAccess, Visitor};
use sha2::{Digest, Sha256};
use std::io::{self, Read as _, Write as _};

const REQUEST: usize = 10 << 20;
const EACH: usize = 1 << 20;
const SOURCES: usize = 8 << 20;
const GRAPH: usize = 16 << 20;
const RESPONSE: usize = 32 << 20;

// Reject a 17th item while decoding. A byte limit alone would allow
// millions of empty strings in a Vec<String>.
struct Inputs;
impl<'de> Visitor<'de> for Inputs {
    type Value = Vec<String>;
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("one to sixteen standalone sources")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut sources = Vec::new();
        let mut total = 0;
        while let Some(text) = seq.next_element::<String>()? {
            total += text.len();
            if text.len() > EACH || total > SOURCES || sources.len() >= 16 {
                return Err(A::Error::custom("source limit"));
            }
            sources.push(text);
        }
        if sources.is_empty() {
            return Err(A::Error::custom("empty request"));
        }
        Ok(sources)
    }
}

struct Frame(Vec<u8>);
impl io::Write for Frame {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() > RESPONSE - self.0.len() {
            return Err(io::Error::other("graph batch response limit"));
        }
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn reject(message: &str) -> u8 {
    eprintln!("graph --batch-json: {message}");
    2
}

fn render(raw: &[u8]) -> Result<Vec<u8>, u8> {
    if raw.len() > REQUEST {
        return Err(reject("request exceeds 10 MiB"));
    }
    let mut decoder = serde_json::Deserializer::from_slice(raw);
    let sources = decoder
        .deserialize_seq(Inputs)
        .and_then(|v| decoder.end().map(|()| v))
        .map_err(|_| reject("expected a bounded array of 1–16 UTF-8 sources"))?;
    let mut output = Frame(Vec::new());
    let limit = || reject("response exceeds 32 MiB");
    let digest = LowerHex(Sha256::digest(raw));
    write!(
        output,
        r#"{{"schema":"semaprax.graph-batch.v1","request":"sha256:{digest:x}","items":["#
    )
    .map_err(|_| limit())?;
    for (index, text) in sources.into_iter().enumerate() {
        let program =
            parse(&text, "snapshot.spx").map_err(|error| super::report(&[error], false))?;
        let diagnostics = verify::verify(&program);
        if diagnostics.iter().any(|d| d.severity.is_error()) {
            return Err(super::report(&diagnostics, false));
        }
        let mut data = graph::to_json(&program).map_err(|errors| super::report(&errors, false))?;
        if data.len() >= GRAPH {
            return Err(reject("graph exceeds 16 MiB"));
        }
        data.push('\n');
        if index > 0 {
            output.write_all(b",").map_err(|_| limit())?;
        }
        let hash = LowerHex(Sha256::digest(text.as_bytes()));
        write!(
            output,
            r#"{{"index":{index},"source":"sha256:{hash:x}","graph":"#
        )
        .map_err(|_| limit())?;
        serde_json::to_writer(&mut output, &data).map_err(|_| limit())?;
        output.write_all(b"}").map_err(|_| limit())?;
    }
    output.write_all(b"]}\n").map_err(|_| limit())?;
    Ok(output.0)
}

pub(super) fn run() -> Result<(), u8> {
    let mut raw = Vec::new();
    io::stdin()
        .lock()
        .take(REQUEST as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(|_| reject("cannot read request"))?;
    let payload = render(&raw)?;
    let mut out = io::stdout().lock();
    out.write_all(&payload)
        .and_then(|()| out.flush())
        .map_err(|_| reject("cannot write response"))
}
