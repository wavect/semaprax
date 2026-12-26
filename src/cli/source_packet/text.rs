//! Literal UTF-8 transport. Comments, strings and incomplete source all use
//! the same wire rules. Only original text is scanned for phrases.
use super::{Files, FILE_LIMIT, LIMIT};
use std::io::Write as _;

// Stable wire identities. The longest matching phrase at the cursor wins.
const TABLE: &[(char, &str)] = &[
    ('A', "module "),
    ('B', "@id(\""),
    ('C', "\")\nfn "),
    ('D', ") -> i64\n{\n    "),
    ('E', ": i64"),
    ('F', "    requires "),
    ('G', "    ensures "),
    ('H', "    uses { "),
    ('I', "permit { "),
    ('J', "process.stdout.write"),
    ('K', "process.args.read"),
    ('L', "process.stdin.read"),
    ('M', ") -> i64"),
    ('N', ") -> "),
    ('O', ": usize"),
    ('P', ": bool"),
    ('Q', ": string"),
    ('R', ": borrow str"),
    ('S', ": own "),
    ('T', "fn "),
    ('U', "    let mut "),
    ('V', "    let "),
    ('W', "\n{\n"),
    ('X', "\n}\n"),
    ('Y', "    decreases "),
    ('Z', " } else { "),
    ('a', "result == "),
    ('b', "process.stderr.write"),
    ('c', "    while "),
    ('d', "    return "),
    ('e', "    if "),
    ('f', "println("),
];

fn encode(mut source: &str) -> Option<String> {
    if source.len() > FILE_LIMIT {
        return None;
    }
    let mut out = String::with_capacity(source.len());
    while !source.is_empty() {
        let longest = TABLE
            .iter()
            .filter(|(_, phrase)| source.starts_with(*phrase))
            .max_by_key(|(_, phrase)| phrase.len());
        if let Some(&(code, phrase)) = longest {
            out.push('~');
            out.push(code);
            source = &source[phrase.len()..];
        } else {
            let ch = source.chars().next()?;
            if ch == '~' {
                out.push('~');
            }
            out.push(ch);
            source = &source[ch.len_utf8()..];
        }
    }
    Some(out)
}

fn decode(packet: &str) -> Option<String> {
    let mut out = String::with_capacity(packet.len().min(FILE_LIMIT));
    let mut chars = packet.chars();
    while let Some(ch) = chars.next() {
        let mut buf = [0; 4];
        let part: &str = if ch == '~' {
            match chars.next()? {
                '~' => "~",
                code => TABLE.iter().find(|(key, _)| *key == code)?.1,
            }
        } else {
            ch.encode_utf8(&mut buf)
        };
        if part.len() > FILE_LIMIT - out.len() {
            return None;
        }
        out.push_str(part);
    }
    Some(out)
}

fn packet(input: &[u8]) -> Option<Files<String>> {
    let (tag, files): (String, Files<String>) = serde_json::from_slice(input).ok()?;
    (tag == "text1" && !files.0.is_empty()).then_some(files)
}

fn render(files: &Files<String>, packing: bool) -> Option<Vec<u8>> {
    // A fixed slice bounds JSON escaping and aggregate expansion as we write.
    let mut bytes = vec![0; LIMIT];
    let mut out = bytes.as_mut_slice();
    if packing {
        out.write_all(br#"["text1","#).ok()?;
    }
    out.write_all(b"{").ok()?;
    for (index, (label, text)) in files.0.iter().enumerate() {
        let value = if packing {
            encode(text)?
        } else {
            let original = decode(text)?;
            if encode(&original)? != *text {
                return None;
            }
            original
        };
        if index != 0 {
            out.write_all(b",").ok()?;
        }
        serde_json::to_writer(&mut out, label).ok()?;
        out.write_all(b":").ok()?;
        serde_json::to_writer(&mut out, &value).ok()?;
    }
    out.write_all(b"}").ok()?;
    if packing {
        out.write_all(b"]").ok()?;
    }
    let used = LIMIT - out.len();
    bytes.truncate(used);
    Some(bytes)
}

pub(super) fn unpack(input: &[u8]) -> Option<Vec<u8>> {
    render(&packet(input)?, false)
}

pub(super) fn pack(input: &[u8]) -> Option<Vec<u8>> {
    let files = packet(input)?;
    let bytes = render(&files, true)?;
    let restored: Files<String> = serde_json::from_slice(&unpack(&bytes)?).ok()?;
    (restored == files).then_some(bytes)
}
