//! Pack or expand i64v1 library modules or explicitly tagged text1 files.
//! Only the scalar projection checks syntax. Neither transport runs source.
mod text;

use semaprax::ast::{BinaryOp, Expr, ExprKind, Function, Type, UnaryOp};
use semaprax::lexer::{lex, TokenKind};
use serde::de::{Error, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::collections::{HashMap, HashSet};
use std::fmt::{self, Write as _};
use std::io::{self, Read, Write as _};

const LIMIT: usize = 65_536;
const FILE_LIMIT: usize = 8192;
const LABEL: &str = "packet.spx";
type Row = [String; 4];
#[derive(PartialEq)]
struct Files<T>(Vec<(String, T)>);

// Collect in wire order and reject duplicate *decoded* keys, including
// escaped spellings. A JSON Value or ordinary map would lose that evidence.
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Files<T> {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        struct Ordered<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Ordered<T> {
            type Value = Files<T>;
            fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
                out.write_str("a map of file labels to file contents")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Files<T>, A::Error> {
                let mut labels = HashSet::new();
                let mut files = Vec::new();
                while let Some(label) = map.next_key::<String>()? {
                    if !name(&label) || !labels.insert(label.clone()) {
                        return Err(A::Error::custom("invalid or duplicate label"));
                    }
                    files.push((label, map.next_value()?));
                }
                Ok(Files(files))
            }
        }
        decoder.deserialize_map(Ordered(std::marker::PhantomData))
    }
}

fn name(s: &str) -> bool {
    !s.is_empty()
        && !s.as_bytes()[0].is_ascii_digit()
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn path(s: &str) -> bool {
    s.split('.').all(name)
}

// Bound work before parsing the wrapper. Every row must contain its own
// complete delimiters and cannot introduce another declaration or comment.
fn bounded(body: &str) -> bool {
    if body.is_empty()
        || body.len() > FILE_LIMIT
        || body.trim() != body
        || !body.bytes().all(|b| (b' '..=b'~').contains(&b))
        || ["//", "/*", "*/"]
            .iter()
            .any(|marker| body.contains(marker))
    {
        return false;
    }
    let Ok(tokens) = lex(body, LABEL) else {
        return false;
    };
    // The final token is EOF.
    if tokens.len() > 257 {
        return false;
    }
    let mut stack = Vec::new();
    use TokenKind::*;
    for token in tokens {
        match token.kind {
            LParen if stack.len() < 32 => stack.push(RParen),
            LBrace if stack.len() < 32 => stack.push(RBrace),
            RParen if stack.pop() == Some(RParen) => {}
            RBrace if stack.pop() == Some(RBrace) => {}
            Ident(_) | Int(_) | IntMinMagnitude | Comma | Plus | Minus | Star | Slash | Percent
            | EqEq | BangEq | Lt | Le | Gt | Ge | AndAnd | OrOr | Eof => {}
            _ => return false,
        }
    }
    stack.is_empty()
}

// Only scalar integer values and intermediate conditions are representable.
// A call is a reference to a same-file row, never an ambient builtin/import.
fn scalar(expr: &Expr, function: &Function, arities: &HashMap<&str, usize>) -> Option<Type> {
    use BinaryOp::*;
    let kind = |value: &Expr| scalar(value, function, arities);
    match &expr.kind {
        ExprKind::Int(_) => Some(Type::I64),
        ExprKind::Var(v) if function.params.iter().any(|p| p.name == *v) => Some(Type::I64),
        ExprKind::Call {
            name,
            args,
            type_arguments,
        } if type_arguments.is_empty()
            && arities.get(name.as_str()) == Some(&args.len())
            && args.iter().all(|a| kind(a) == Some(Type::I64)) =>
        {
            Some(Type::I64)
        }
        ExprKind::Unary {
            op: UnaryOp::Neg,
            value,
        } if kind(value) == Some(Type::I64) => Some(Type::I64),
        ExprKind::Block { statements, tail } if statements.is_empty() => kind(tail),
        ExprKind::If {
            condition,
            then_branch,
            else_branch,
        } if kind(condition) == Some(Type::Bool) => {
            let yes = kind(then_branch)?;
            (kind(else_branch)? == yes).then_some(yes)
        }
        ExprKind::Binary { op, left, right } => {
            let operand = kind(left)?;
            if operand != kind(right)? {
                return None;
            }
            match op {
                Add | Sub | Mul | Div | Rem if operand == Type::I64 => Some(Type::I64),
                Lt | Le | Gt | Ge if operand == Type::I64 => Some(Type::Bool),
                And | Or if operand == Type::Bool => Some(Type::Bool),
                Eq | Ne => Some(Type::Bool),
                _ => None,
            }
        }
        _ => None,
    }
}

fn expand(module: &str, rows: &[Row]) -> Option<String> {
    if rows.is_empty() || module.len() > FILE_LIMIT {
        return None;
    }
    let mut source = format!("module {module};\n");
    let mut ids = HashSet::new();
    let mut arities = HashMap::new();
    for [id, function, params, body] in rows {
        if !path(id) || !ids.insert(id) || !name(function) || !bounded(body) {
            return None;
        }
        let mut names = HashSet::new();
        write!(source, "\n@id(\"{id}\")\nfn {function}(").ok()?;
        if !params.is_empty() {
            for param in params.split(' ') {
                if !name(param) || !names.insert(param) {
                    return None;
                }
                if names.len() > 1 {
                    source.push_str(", ");
                }
                write!(source, "{param}: i64").ok()?;
                if source.len() > FILE_LIMIT {
                    return None;
                }
            }
        }
        if arities.insert(function.as_str(), names.len()).is_some() {
            return None;
        }
        write!(source, ") -> i64\n{{\n    {body}\n}}\n").ok()?;
        if source.len() > FILE_LIMIT {
            return None;
        }
    }
    let program = semaprax::parse(&source, LABEL).ok()?;
    if program.module != module || program.functions.len() != rows.len() {
        return None;
    }
    for (f, [id, function, params, _]) in program.functions.iter().zip(rows) {
        if !f.explicit_id
            || f.stable_id != *id
            || f.name != *function
            || f.return_type != Type::I64
            || !f
                .params
                .iter()
                .map(|p| p.name.as_str())
                .eq(params.split_ascii_whitespace())
            || scalar(&f.body, f, &arities) != Some(Type::I64)
        {
            return None;
        }
    }
    (semaprax::format::canonical(&program) == source).then_some(source)
}

fn unpack(input: &[u8]) -> Option<Vec<u8>> {
    if input.len() > LIMIT {
        return None;
    }
    let Ok((version, module, Files(files))) =
        serde_json::from_slice::<(String, String, Files<Vec<Row>>)>(input)
    else {
        return text::unpack(input);
    };
    if version != "i64v1" || !path(&module) || files.is_empty() {
        return None;
    }
    let mut out = vec![b'{'];
    for (label, rows) in files {
        let source = expand(&module, &rows)?;
        if out.len() > 1 {
            out.push(b',');
        }
        serde_json::to_writer(&mut out, &label).ok()?;
        out.push(b':');
        serde_json::to_writer(&mut out, &source).ok()?;
        if out.len() >= LIMIT {
            return None;
        }
    }
    out.push(b'}');
    Some(out)
}

// Recognize only the layout emitted by expand. This extracts candidate
// rows without feeding arbitrary source to the parser. The acceptance
// decision below belongs to unpack and a byte comparison of every file.
fn rows(source: &str) -> Option<(&str, Vec<Row>)> {
    if source.len() > FILE_LIMIT {
        return None;
    }
    let mut lines = source.lines();
    let module = lines.next()?.strip_prefix("module ")?.strip_suffix(';')?;
    let mut rows = Vec::new();
    while let Some(separator) = lines.next() {
        if !separator.is_empty() {
            return None;
        }
        let id = lines.next()?.strip_prefix("@id(\"")?.strip_suffix("\")")?;
        let (function, params) = lines
            .next()?
            .strip_prefix("fn ")?
            .strip_suffix(") -> i64")?
            .split_once('(')?;
        let names = if params.is_empty() {
            String::new()
        } else {
            params
                .split(", ")
                .map(|p| p.strip_suffix(": i64"))
                .collect::<Option<Vec<_>>>()?
                .join(" ")
        };
        if lines.next()? != "{" {
            return None;
        }
        let body = lines.next()?.strip_prefix("    ")?;
        if lines.next()? != "}" {
            return None;
        }
        rows.push([id.to_owned(), function.to_owned(), names, body.to_owned()]);
    }
    Some((module, rows))
}

fn pack(input: &[u8]) -> Option<Vec<u8>> {
    if input.len() > LIMIT {
        return None;
    }
    if input.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'[') {
        return text::pack(input);
    }
    let sources: Files<String> = serde_json::from_slice(input).ok()?;
    let mut out = br#"["i64v1","#.to_vec();
    let mut common = None;
    for (label, source) in &sources.0 {
        let (module, rows) = rows(source)?;
        if let Some(first) = common {
            if module != first {
                return None;
            }
            out.push(b',');
        } else {
            common = Some(module);
            serde_json::to_writer(&mut out, module).ok()?;
            out.extend_from_slice(b",{");
        }
        serde_json::to_writer(&mut out, label).ok()?;
        out.push(b':');
        serde_json::to_writer(&mut out, &rows).ok()?;
        if out.len() > LIMIT - 2 {
            return None;
        }
    }
    common?;
    out.extend_from_slice(b"}]");
    let restored: Files<String> = serde_json::from_slice(&unpack(&out)?).ok()?;
    (restored == sources).then_some(out)
}

pub(crate) fn run(args: &[String]) -> Result<(), u8> {
    let encode = match args {
        [verb] if verb == "pack" => true,
        [verb] if verb == "unpack" => false,
        _ => {
            eprintln!("Usage: semaprax source-packet pack|unpack");
            return Err(1);
        }
    };
    let mut input = Vec::new();
    let output = io::stdin()
        .lock()
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut input)
        .ok()
        .and_then(|_| if encode { pack(&input) } else { unpack(&input) })
        .ok_or_else(|| {
            let kind = if encode { "sources" } else { "packet" };
            eprintln!("source-packet: invalid i64v1 {kind}");
            1u8
        })?;
    io::stdout().lock().write_all(&output).map_err(|_| 1)
}
