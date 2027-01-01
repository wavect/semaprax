//! A line-oriented front end to the same revision checks and replay logic.
use super::*;
use semaprax::diagnostic::terminal_field;
use std::io::IsTerminal;

const EMPTY: &str = "module scratch;\n\nfn main() -> i64\n{\n    0\n}\n";
const HELP: &str = "expression | let name = expression | :type expression | :export expression | :edit [path] old => new | :undo | :reset [module source] | :quit";

fn reset(project: bool, at: u64) -> Value {
    if project {
        json!({"op":"open","at":at})
    } else {
        json!({"op":"reset","at":at,"source":EMPTY})
    }
}

fn command(line: &str, project: bool, at: u64) -> Option<Value> {
    Some(match line {
        ":reset" => reset(project, at),
        ":undo" => json!({"op":"undo","at":at}),
        _ if line.starts_with(":reset ") && !project => {
            json!({"op":"reset","at":at,"source":line[7..].trim()})
        }
        _ if line.starts_with(":type ") || line.starts_with(":export ") => {
            let (op, expr) = line[1..].split_once(' ')?;
            json!({"op":op,"at":at,"expr":expr.trim()})
        }
        _ if line.starts_with(":edit ") => {
            let edit = &line[6..];
            let (path, edit) = if project {
                edit.split_once(' ')?
            } else {
                ("", edit)
            };
            let (old, new) = edit.split_once(" => ")?;
            let mut item = json!({"op":"edit","at":at,"old":old,"new":new});
            if project {
                item["path"] = json!(path);
            }
            item
        }
        _ if line.starts_with("let ") => {
            let (name, expr) = line[4..].split_once('=')?;
            json!({"op":"let","at":at,"name":name.trim(),"expr":expr.trim()})
        }
        _ if line.starts_with(':') => return None,
        _ => json!({"op":"eval","at":at,"expr":line}),
    })
}

fn display(answer: &Value) -> String {
    if let Some(source) = answer["source"].as_str() {
        // Preserve newlines and neutralize other terminal control characters.
        return source
            .lines()
            .map(|line| format!("{}\n", terminal_field(line)))
            .collect();
    }
    if answer["status"] != "ok" {
        return format!("{}\n", terminal_field(&answer.to_string()));
    }
    let ty = answer["type"].as_str().unwrap_or("");
    if ty.is_empty() {
        return format!("version {}\n", answer["version"]);
    }
    if let Some(location) = answer.get("location") {
        return format!(
            "{} at {}:{}  {}\n",
            terminal_field(ty),
            location["line"],
            location["column"],
            terminal_field(&answer["dependencies"].to_string())
        );
    }
    let value = answer["value"].as_str().unwrap_or("<computed>");
    format!("{} = {}\n", terminal_field(ty), terminal_field(value))
}

pub(super) fn serve<S: Protocol>(mut session: S, project: bool) -> Result<(), u8> {
    let terminal = io::stdin().is_terminal();
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut remaining = SESSION_INPUT;
    let mut left = SESSION_OUTPUT;
    let mut at = 0;
    for index in 0..FRAMES {
        let item = if index == 0 {
            reset(project, 0)
        } else {
            if terminal {
                eprint!("spx[{at}]> ");
            }
            let mut line = Vec::new();
            let read = input
                .by_ref()
                .take((REQUEST + 2).min(remaining + 1) as u64)
                .read_until(b'\n', &mut line)
                .map_err(|_| protocol("could not read input"))?;
            if read == 0 {
                return Ok(());
            }
            if read > remaining || read > REQUEST + 1 || line.pop() != Some(b'\n') {
                return Err(protocol("expected a bounded complete line"));
            }
            remaining -= read;
            let text = std::str::from_utf8(&line)
                .map_err(|_| protocol("expected UTF-8"))?
                .trim();
            if text == ":quit" {
                return Ok(());
            }
            if text.is_empty() {
                continue;
            }
            let Some(request) = command(text, project, at) else {
                eprintln!("{HELP}");
                continue;
            };
            request
        };
        let request =
            serde_json::from_value(item.clone()).map_err(|_| protocol("invalid command"))?;
        let answer: Value =
            serde_json::from_str(&reply(&mut session, request, item.to_string().as_bytes()))
                .map_err(|_| protocol("invalid reply"))?;
        at = answer["version"]
            .as_u64()
            .ok_or_else(|| protocol("missing version"))?;
        let text = display(&answer);
        left = left
            .checked_sub(text.len())
            .ok_or_else(|| protocol("output limit exceeded"))?;
        output
            .write_all(text.as_bytes())
            .and_then(|()| output.flush())
            .map_err(|_| protocol("could not write reply"))?;
    }
    Err(protocol("frame limit exceeded"))
}
