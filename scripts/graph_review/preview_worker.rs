//! Private review driver. The caller owns an empty working directory and
//! stages probe.spx for interpreter calls. No path or command comes from IPC.
//! Keep the same library calls on one-shot and resident invocations.
#![forbid(unsafe_code)]
use semaprax::{graph, interpreter, parse, verify};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::{self, BufRead, Read, Write};
use std::path::Path;
use std::process::ExitCode;

const SOURCE: usize = 1 << 20;
const FRAME: usize = 8 << 20;
const REPLY: usize = 32 << 20;
const MAX_CALLS: usize = 4096;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    seq: usize,
    op: String,
    source: String,
    function: String,
    #[serde(deserialize_with = "arguments")]
    args: Vec<String>,
}

// Bound element count during deserialization. Even a small frame can
// otherwise contain millions of empty strings.
fn arguments<'de, D: serde::Deserializer<'de>>(decoder: D) -> Result<Vec<String>, D::Error> {
    struct Arguments;
    impl<'de> serde::de::Visitor<'de> for Arguments {
        type Value = Vec<String>;
        fn expecting(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
            out.write_str("up to 256 argument strings")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> Result<Self::Value, A::Error> {
            let mut args = Vec::new();
            while let Some(value) = seq.next_element::<String>()? {
                if args.len() == 256 {
                    return Err(serde::de::Error::custom("argument limit"));
                }
                args.push(value);
            }
            Ok(args)
        }
    }
    decoder.deserialize_seq(Arguments)
}

fn read(name: &str) -> Option<String> {
    let path = Path::new(name);
    if !path.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(SOURCE as u64 + 1)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() <= SOURCE).then_some(text)
}

fn snapshot(source: &str) -> Option<String> {
    let program = parse(source, "snapshot.spx").ok()?;
    if verify::verify(&program)
        .iter()
        .any(|d| d.severity.is_error())
    {
        return None;
    }
    let data = graph::to_json(&program).ok()?;
    (data.len() < 16 << 20).then_some(data)
}

fn execute(r: Request) -> Option<(u8, String)> {
    if r.source.len() > SOURCE || r.args.len() > 256 {
        return None;
    }
    let (mut text, returned) = match r.op.as_str() {
        "graph" if r.function.is_empty() && r.args.is_empty() => (snapshot(&r.source)?, true),
        "interpret" | "trace" => {
            if r.function.is_empty()
                || r.function.starts_with('-')
                || r.function.contains('\0')
                || r.args.iter().any(|s| s.contains('\0'))
                || read("probe.spx")? != r.source
            {
                return None;
            }
            let options = interpreter::InterpreterOptions::default();
            let path = Path::new("probe.spx");
            let result = if r.op == "trace" {
                if !r.args.is_empty() {
                    return None;
                }
                interpreter::contract_trace::run(path, &r.function, &options).ok()?
            } else {
                let evaluated =
                    interpreter::interpret(path, &r.function, &r.args, &options).ok()?;
                (evaluated.envelope, evaluated.returned)
            };
            if read("probe.spx")? != r.source {
                return None;
            }
            result
        }
        _ => return None,
    };
    text.push('\n');
    Some((u8::from(!returned), text))
}

fn answer(frame: &[u8], seq: usize) -> Option<Vec<u8>> {
    if frame.len() > FRAME
        || !frame.starts_with(b"{")
        || frame.contains(&b'\r')
        || !frame.ends_with(b"\n")
        || seq > MAX_CALLS
    {
        return None;
    }
    let req: Request = serde_json::from_slice(frame).ok()?;
    if req.seq != seq {
        return None;
    }
    let (code, data) = execute(req)?;
    let request = format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(frame))
    );
    let mut out = serde_json::to_vec(&serde_json::json!({
        "seq":seq, "request":request, "code":code, "data":data
    }))
    .ok()?;
    out.push(b'\n');
    (out.len() <= REPLY).then_some(out)
}

// These are closed formatter inputs, independent of the source under review.
// Each enters its own renderer before the common owned handoff. The ordinary
// snapshot below still checks the graph and completes any missing derivations.
fn warm_formats(parallel: bool) -> Option<()> {
    use semaprax::ast::{Expr, ExprKind, UnaryOp};
    let expr = |kind| Expr {
        kind,
        span: Default::default(),
    };
    let examples = [
        (ExprKind::Char(97), "'a'"),
        (ExprKind::String("x".into()), "\"x\""),
        (
            ExprKind::Unary {
                op: UnaryOp::Not,
                value: Box::new(expr(ExprKind::Bool(false))),
            },
            "!false",
        ),
        (ExprKind::Bool(true), "true"),
    ];
    std::thread::scope(|scope| {
        let mut jobs = Vec::new();
        let mut valid = true;
        for (kind, expected) in &examples {
            let check = || semaprax::format::expr(&expr(kind.clone()), 0) == *expected;
            if parallel {
                // Resource exhaustion falls back to the same fixed check inline.
                if let Ok(job) = std::thread::Builder::new()
                    .stack_size(4 << 20)
                    .spawn_scoped(scope, check)
                {
                    jobs.push(job);
                    continue;
                }
            }
            valid &= check();
        }
        let graph = snapshot("module probe;\n@id(\"app.main\") fn main() -> i64 { 0 }\n");
        valid &= graph.is_some();
        for job in jobs {
            valid &= job.join().unwrap_or(false);
        }
        valid.then_some(())
    })
}

fn serve(parallel: bool) -> Option<u8> {
    warm_formats(parallel)?;
    let mut output = io::stdout().lock();
    output.write_all(b"ready\n").ok()?;
    output.flush().ok()?;
    let mut input = io::stdin().lock();
    for seq in 1..=MAX_CALLS + 1 {
        let mut line = Vec::new();
        if input
            .by_ref()
            .take(FRAME as u64 + 1)
            .read_until(b'\n', &mut line)
            .ok()?
            == 0
        {
            return Some(0);
        }
        let response = answer(&line, seq)?;
        output.write_all(&response).ok()?;
        output.flush().ok()?;
    }
    None
}

fn run(args: &[String]) -> Option<u8> {
    let req = match args {
        [op] if op == "--preview-worker" => return serve(true),
        [op] if op == "--preview-worker-serial" => return serve(false),
        [op, path] if op == "graph" && path == "snapshot.spx" => Request {
            op: op.clone(),
            source: read(path)?,
            seq: 1,
            function: String::new(),
            args: vec![],
        },
        [op, path, flag, function, tail @ ..]
            if op == "interpret" && path == "probe.spx" && flag == "--function" =>
        {
            let trace = matches!(tail, [flag] if flag=="--contract-trace");
            let mut args = Vec::new();
            if !trace {
                for pair in tail.chunks(2) {
                    if pair.len() != 2 || pair[0] != "--arg" {
                        return None;
                    }
                    args.push(pair[1].clone());
                }
            }
            Request {
                op: if trace { "trace".into() } else { op.clone() },
                source: read(path)?,
                seq: 1,
                function: function.clone(),
                args,
            }
        }
        _ => return None,
    };
    let (status, data) = execute(req)?;
    io::stdout().lock().write_all(data.as_bytes()).ok()?;
    Some(status)
}

fn main() -> ExitCode {
    run(&std::env::args().skip(1).collect::<Vec<_>>())
        .unwrap_or(2)
        .into()
}
