//! `semaprax certificate`: the receipt of a `--certify` build.
//!
//! `explain` shows the claim and runs no proof. `verify` starts the separate checker,
//! `proofs/kernel-stack/codec/certificate.py`, and adds nothing to its verdict: the
//! caller names the checker, so this compiler does not vouch for its own output.
//! `export-checker` writes the files of that checker.
use semaprax::digest_hex::LowerHex;
use semaprax::wasm_receipt::{FILE_NAME, SCHEMA};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;

mod checker;

pub(crate) enum CertificateCommand {
    Explain(PathBuf),
    Verify {
        executable: PathBuf,
        args: Vec<String>,
    },
    ExportChecker(PathBuf),
}

const OPTIONS: [&str; 6] = [
    "--python",
    "--checker",
    "--lean",
    "--scratch",
    "--replay",
    "--source",
];

/// `Verify` holds the arguments of Python.
pub(crate) fn parse(args: &[String]) -> Result<CertificateCommand, u8> {
    let (action, module, options) = match args {
        [action, module, options @ ..] if !module.starts_with('-') => (action, module, options),
        _ => {
            return usage(
                "requires explain|verify and <app.wasm>, or export-checker and <directory>",
            )
        }
    };
    match action.as_str() {
        "explain" if options.is_empty() => {
            return Ok(CertificateCommand::Explain(module.into()));
        }
        "explain" => return usage("explain takes only <app.wasm>"),
        "export-checker" if options.is_empty() => {
            return Ok(CertificateCommand::ExportChecker(module.into()));
        }
        "export-checker" => return usage("export-checker takes only <directory>"),
        "verify" => {}
        _ => return usage("requires explain, verify or export-checker"),
    }
    let mut values: [Option<&String>; OPTIONS.len()] = [None; OPTIONS.len()];
    for option in options.chunks(2) {
        let [name, value] = option else {
            return usage(&format!("option `{}` requires a value", option[0]));
        };
        let Some(at) = OPTIONS.iter().position(|known| known == name) else {
            return usage(&format!("unknown option `{name}`"));
        };
        if values[at].replace(value).is_some() {
            return usage(&format!("option `{name}` may not be repeated"));
        }
    }
    let [interpreter, Some(checker), Some(_), Some(_), ..] = values else {
        return usage("verify requires --checker, --lean and --scratch");
    };
    let executable = match interpreter {
        Some(path) if Path::new(path).is_absolute() => PathBuf::from(path),
        Some(_) => return usage("--python requires an absolute path"),
        None => PathBuf::from("python3"),
    };
    // A checker path starting with a dash is still a path to a script.
    let mut python: Vec<String> = ["-I", "-B", "--"].map(String::from).to_vec();
    python.push(checker.clone());
    python.extend(["--module".into(), module.clone(), "--receipt".into()]);
    python.push(receipt_path(Path::new(module)).display().to_string());
    for (name, value) in OPTIONS.iter().zip(values).skip(2) {
        if let Some(value) = value {
            python.extend([(*name).to_owned(), value.clone()]);
        }
    }
    Ok(CertificateCommand::Verify {
        executable,
        args: python,
    })
}

pub(crate) fn run(command: CertificateCommand) -> Result<(), u8> {
    match command {
        CertificateCommand::Explain(module) => {
            let text = std::fs::read(&module)
                .and_then(|raw| Ok((raw, std::fs::read(receipt_path(&module))?)))
                .map_err(|error| error.to_string())
                .and_then(|(raw, receipt)| explain(&raw, &receipt));
            match text {
                Ok(text) => {
                    print!("{text}");
                    Ok(())
                }
                Err(reason) => refused(&reason),
            }
        }
        CertificateCommand::ExportChecker(target) => match checker::export(&target) {
            Ok(text) => {
                print!("{text}");
                Ok(())
            }
            Err(error) => refused(&format!("cannot write {}: {error}", target.display())),
        },
        // The exit codes of the checker are 0, 3 for an uncertified export, and 1.
        CertificateCommand::Verify { executable, args } => {
            match Command::new(&executable).args(args).status() {
                Ok(status) if status.success() => Ok(()),
                Ok(status) => Err(status
                    .code()
                    .and_then(|code| u8::try_from(code).ok())
                    .unwrap_or(1)),
                Err(error) => refused(&format!("cannot start {}: {error}", executable.display())),
            }
        }
    }
}

fn receipt_path(module: &Path) -> PathBuf {
    module.with_file_name(FILE_NAME)
}

/// The claim of `receipt` in words, if it is a receipt of the module `raw`.
fn explain(raw: &[u8], receipt: &[u8]) -> Result<String, String> {
    let receipt: Value = serde_json::from_slice(receipt).map_err(|error| error.to_string())?;
    if receipt["schema"] != SCHEMA {
        return Err("the receipt has another schema".into());
    }
    let digest = format!("{:x}", LowerHex(Sha256::digest(raw)));
    if receipt["module"]["sha256"] != digest.as_str() || receipt["module"]["bytes"] != raw.len() {
        return Err("the receipt is of another module".into());
    }
    let (Some(rows), Some(source)) = (receipt["exports"].as_array(), receipt["source"].as_str())
    else {
        return Err("the receipt is malformed".into());
    };
    let mut text = format!(
        "module {digest}, {} bytes\nsource {:x}\n",
        raw.len(),
        LowerHex(Sha256::digest(source.as_bytes()))
    );
    for row in rows {
        let (Some(name), Some(status)) = (row["name"].as_str(), row["status"].as_str()) else {
            return Err("the receipt is malformed".into());
        };
        // A receipt can claim a proof candidate. Only the checker can certify
        // it. In particular never print a receipt-supplied status verbatim.
        let reason = match (status, row.get("reason")) {
            ("claimed", None) => None,
            ("uncertified", Some(Value::String(reason))) if !reason.is_empty() => Some(reason),
            _ => return Err("the receipt has an invalid export claim".into()),
        };
        let name = stable_id(name).unwrap_or_else(|| name.to_owned());
        text.push_str(&format!("export {name:?}: {status}"));
        if let Some(reason) = reason {
            text.push_str(&format!(", {reason:?}"));
        }
        text.push('\n');
    }
    text.push_str(
        "No proof ran. `claimed` says that the export should compute what its function in \
         the source means. `semaprax certificate verify` checks that with Lean.\n",
    );
    Ok(text)
}

/// The identity in the name of a selected export.
fn stable_id(name: &str) -> Option<String> {
    let digits = name.strip_prefix("spx_scalar_")?.as_bytes();
    if digits.len() % 2 != 0 || !digits.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let bytes = digits
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect::<Option<Vec<_>>>()?;
    String::from_utf8(bytes).ok()
}

fn refused<T>(reason: &str) -> Result<T, u8> {
    eprintln!("refused: {reason}");
    Err(1)
}

fn usage<T>(reason: &str) -> Result<T, u8> {
    eprintln!("certificate: {reason}");
    Err(2)
}

#[cfg(test)]
mod tests {
    use super::super::project::strings;
    use super::*;

    #[test]
    fn grammar_is_closed() {
        let CertificateCommand::Verify {
            executable,
            args: python,
        } = parse(&strings(&[
            "verify",
            "web/app.wasm",
            "--lean",
            "lean",
            "--checker",
            "c.py",
            "--scratch",
            "tmp",
        ]))
        .unwrap()
        else {
            panic!("verify")
        };
        assert_eq!(executable, Path::new("python3"));
        let receipt = Path::new("web").join(FILE_NAME).display().to_string();
        assert_eq!(
            python,
            strings(&[
                "-I",
                "-B",
                "--",
                "c.py",
                "--module",
                "web/app.wasm",
                "--receipt",
                &receipt,
                "--lean",
                "lean",
                "--scratch",
                "tmp",
            ])
        );
        let mut selected = strings(&[
            "verify",
            "web/app.wasm",
            "--checker",
            "c.py",
            "--lean",
            "lean",
            "--scratch",
            "tmp",
            "--python",
            "relative/python",
        ]);
        assert_eq!(parse(&selected).err(), Some(2));
        let path = std::env::current_exe().unwrap();
        *selected.last_mut().unwrap() = path.display().to_string();
        let CertificateCommand::Verify { executable, args } = parse(&selected).unwrap() else {
            panic!("verify")
        };
        assert_eq!(executable, path);
        assert_eq!(args, python);
        for malformed in [
            &[][..],
            &["explain"][..],
            &["explain", "--json"][..],
            &["explain", "a.wasm", "extra"][..],
            &["prove", "a.wasm"][..],
            &["export-checker"][..],
            &["export-checker", "checker", "extra"][..],
            &["verify", "a.wasm"][..],
            &["verify", "a.wasm", "--checker", "c.py", "--lean", "lean"][..],
            &["verify", "a.wasm", "--checker"][..],
            &["verify", "a.wasm", "--lean", "a", "--lean", "b"][..],
            &["verify", "a.wasm", "--module", "b.wasm"][..],
        ] {
            assert_eq!(parse(&strings(malformed)).err(), Some(2), "{malformed:?}");
        }
    }

    #[test]
    fn a_claim_is_explained_and_another_module_is_refused() {
        let raw = b"module";
        let receipt = serde_json::json!({
            "schema": SCHEMA,
            "module": {"sha256": format!("{:x}", LowerHex(Sha256::digest(raw))), "bytes": 6},
            "exports": [
                {"name": "spx_scalar_6170702e66", "status": "claimed"},
                {"name": "other", "status": "uncertified", "reason": "is\nrecursive"},
            ],
            "source": "module app;\n",
        })
        .to_string();
        let text = explain(raw, receipt.as_bytes()).unwrap();
        assert!(text.contains("export \"app.f\": claimed\n"), "{text}");
        // A receipt cannot add a line of its own.
        assert!(
            text.contains("export \"other\": uncertified, \"is\\nrecursive\"\n"),
            "{text}"
        );
        assert!(text.contains("No proof ran."), "{text}");
        for invalid in ["certified", "claimed\\nforged", "uncertified"] {
            let forged = receipt.replace("\"claimed\"", &format!("\"{invalid}\""));
            assert!(explain(raw, forged.as_bytes()).is_err(), "{forged}");
        }
        assert_eq!(
            explain(b"modulf", receipt.as_bytes()).unwrap_err(),
            "the receipt is of another module"
        );
    }
}
