//! `semaprax skills`: installed, authority-free agent guidance.

use std::path::{Path, PathBuf};

use semaprax::diagnostic::Diagnostic;
use semaprax::installed_guidance::{installed_skill, InstalledSkill};

/// The short generated language skill, `skills get language --text`.
const LANGUAGE_SKILL: &str = include_str!("../../skills/semaprax/SKILL.md");

pub(crate) enum SkillsGet {
    Get {
        skill: InstalledSkill,
        text: bool,
    },
    /// `skills install [<dir>]`: the directory, `.` when omitted.
    Install(PathBuf),
}

pub(crate) fn parse(args: &[String]) -> Result<SkillsGet, u8> {
    match args {
        [command] if command == "install" => return Ok(SkillsGet::Install(PathBuf::from("."))),
        [command, directory] if command == "install" && !directory.starts_with('-') => {
            return Ok(SkillsGet::Install(PathBuf::from(directory)));
        }
        _ => {}
    }
    let (command, skill, text) = match args {
        [command, skill] => (command, skill, false),
        [command, skill, option] if skill == "language" && option == "--text" => {
            (command, skill, true)
        }
        _ => return usage(),
    };
    if command != "get" {
        return usage();
    }
    let skill = InstalledSkill::parse(skill).ok_or_else(|| {
        eprintln!(
            "unknown installed skill `{skill}`; expected agent, language, graph, stdlib, packages, or effects"
        );
        2
    })?;
    Ok(SkillsGet::Get { skill, text })
}

pub(crate) fn run(request: SkillsGet, report: impl Fn(&[Diagnostic]) -> u8) -> Result<(), u8> {
    let (skill, text) = match request {
        SkillsGet::Get { skill, text } => (skill, text),
        SkillsGet::Install(directory) => {
            return match install(&directory) {
                Ok(lines) => {
                    print!("{lines}");
                    Ok(())
                }
                Err(refusal) => {
                    eprintln!("skills install refused: {refusal}");
                    Err(1)
                }
            };
        }
    };
    if text {
        print!("{LANGUAGE_SKILL}");
        return Ok(());
    }
    let guidance = installed_skill(skill).map_err(|errors| report(&errors))?;
    print!("{}", guidance.to_json());
    Ok(())
}

fn usage<T>() -> Result<T, u8> {
    eprintln!(
        "skills requires exactly get <agent|language|graph|stdlib|packages|effects>, get language --text, or install [<dir>]"
    );
    Err(2)
}

/// The managed block of an installed file starts and ends with these lines.
/// `skills install` writes nothing outside them.
const START: &str = "<!-- semaprax:skills:start -->";
const END: &str = "<!-- semaprax:skills:end -->";
const SKILL_DIRECTORY: [&str; 3] = [".claude", "skills", "semaprax"];
const SKILL_FILE: &str = ".claude/skills/semaprax/SKILL.md";
const GUIDE_FILE: &str = "AGENTS.md";
/// The section of `AGENTS.md`; the skill file holds the rules themselves.
const GUIDE_BLOCK: &str = "## SEMAPRAX\n\nThis project holds SEMAPRAX source (`.spx` files, `semaprax.toml`). Read\n`.claude/skills/semaprax/SKILL.md` before writing or fixing it. Run\n`semaprax fmt <file> && semaprax check <file>` and follow the `help:` line of the\nfirst diagnostic, or `semaprax help diagnostic <code>`. `semaprax help language\ntopics` lists the reference. `semaprax skills install` refreshes this section.\n";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Change {
    Created,
    Updated,
    Unchanged,
}

/// What one file becomes: its change and its complete new text.
///
/// - No file: `prefix`, then the block between the markers.
/// - One start marker before one end marker: only the text between them is
///   replaced.
/// - No marker: the block is appended when `append` allows it (a guide the
///   project wrote itself); otherwise the file is unmanaged and refused.
/// - Any other marker arrangement is refused.
fn planned(
    existing: Option<&str>,
    prefix: &str,
    block: &str,
    append: bool,
) -> Result<(Change, String), &'static str> {
    let managed = format!("{START}\n{block}{END}");
    let Some(text) = existing else {
        return Ok((Change::Created, format!("{prefix}{managed}\n")));
    };
    let next = match (text.matches(START).count(), text.matches(END).count()) {
        (0, 0) if append => {
            let gap = match text {
                "" => "",
                text if text.ends_with("\n\n") => "",
                text if text.ends_with('\n') => "\n",
                _ => "\n\n",
            };
            format!("{text}{gap}{managed}\n")
        }
        (0, 0) => return Err("the file exists without the semaprax:skills markers; it is not managed by this command"),
        (1, 1) => {
            let start = text.find(START).expect("counted");
            let end = text.find(END).expect("counted");
            if end < start {
                return Err("the semaprax:skills end marker precedes the start marker");
            }
            format!("{}{managed}{}", &text[..start], &text[end + END.len()..])
        }
        _ => return Err("the semaprax:skills markers are missing or repeated"),
    };
    let change = if next == text {
        Change::Unchanged
    } else {
        Change::Updated
    };
    Ok((change, next))
}

/// The text of a regular file, `None` where nothing exists. A link, a
/// directory or text that is not UTF-8 is refused: the command follows no
/// link and replaces no file it cannot read whole.
fn regular_text(path: &Path) -> Result<Option<String>, String> {
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot inspect it: {error}")),
        Ok(metadata) if !metadata.file_type().is_file() => {
            Err("it is not a regular file".to_owned())
        }
        Ok(_) => std::fs::read_to_string(path)
            .map(Some)
            .map_err(|error| format!("cannot read it as UTF-8 text: {error}")),
    }
}

/// Put `text` at `path` through a new file beside it and one rename, so a
/// reader sees the old text or the new one. The target must still hold
/// `planned_from`, the text the plan was made from: a file that another writer
/// created, changed or removed in between is refused and left as it is.
fn replace(path: &Path, planned_from: Option<&str>, text: &str) -> Result<(), String> {
    use std::io::Write;

    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("its name is not UTF-8")?;
    let staged = path.with_file_name(format!(".{name}.semaprax-skills-{}", std::process::id()));
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staged)
        .and_then(|mut file| {
            file.write_all(text.as_bytes())?;
            file.sync_all()
        })
        .map_err(|error| format!("cannot write beside it: {error}"));
    let published = written.and_then(|()| {
        if regular_text(path)?.as_deref() != planned_from {
            return Err("it changed while the command ran; nothing was written to it".to_owned());
        }
        std::fs::rename(&staged, path).map_err(|error| format!("cannot replace it: {error}"))
    });
    if published.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    published
}

/// Install the language skill and the guide section below `directory`.
/// Every file is planned before the first write, so a refusal changes
/// nothing. A second run reports `unchanged` for both files.
fn install(directory: &Path) -> Result<String, String> {
    if !std::fs::symlink_metadata(directory).is_ok_and(|metadata| metadata.is_dir()) {
        return Err(format!(
            "{} is not an existing directory",
            directory.display()
        ));
    }
    // A link in the skill path would move the write out of the project.
    let mut parent = directory.to_path_buf();
    for component in SKILL_DIRECTORY {
        parent.push(component);
        match std::fs::symlink_metadata(&parent) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Ok(metadata) if metadata.is_dir() => {}
            _ => return Err(format!("{}: it is not a directory", parent.display())),
        }
    }
    let (front, body) = LANGUAGE_SKILL
        .strip_prefix("---\n")
        .and_then(|rest| rest.find("\n---\n").map(|end| end + "---\n\n---\n".len()))
        .map_or(("", LANGUAGE_SKILL), |end| LANGUAGE_SKILL.split_at(end));
    let body = format!("{}\n", body.trim_matches('\n'));
    let mut plans = Vec::new();
    for (name, prefix, block, append) in [
        (SKILL_FILE, front, body.as_str(), false),
        (GUIDE_FILE, "", GUIDE_BLOCK, true),
    ] {
        let path = directory.join(name);
        let existing = regular_text(&path).map_err(|reason| format!("{name}: {reason}"))?;
        let (change, text) = planned(existing.as_deref(), prefix, block, append)
            .map_err(|reason| format!("{name}: {reason}"))?;
        plans.push((name, path, existing, change, text));
    }
    let mut lines = String::new();
    for (name, path, existing, change, text) in plans {
        if change != Change::Unchanged {
            if name == SKILL_FILE {
                std::fs::create_dir_all(&parent)
                    .map_err(|error| format!("{name}: cannot create its directory: {error}"))?;
            }
            replace(&path, existing.as_deref(), &text)
                .map_err(|reason| format!("{name}: {reason}"))?;
        }
        let word = match change {
            Change::Created => "created",
            Change::Updated => "updated",
            Change::Unchanged => "unchanged",
        };
        lines.push_str(&format!("{word} {name}\n"));
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::super::project::strings;
    use super::*;

    #[test]
    fn installed_skill_grammar_is_closed() {
        for skill in InstalledSkill::ALL {
            assert!(parse(&strings(&["get", skill.as_str()])).is_ok());
        }
        for malformed in [
            &[][..],
            &["get"][..],
            &["list", "agent"][..],
            &["get", "unknown"][..],
            &["get", "agent", "extra"][..],
            &["install", "a", "b"][..],
            &["install", "--force"][..],
        ] {
            assert!(parse(&strings(malformed)).is_err(), "{malformed:?}");
        }
        assert!(matches!(
            parse(&strings(&["install"])),
            Ok(SkillsGet::Install(directory)) if directory == Path::new(".")
        ));
    }

    #[test]
    fn install_writes_only_between_its_markers() {
        let block = "new\n";
        let fresh = planned(None, "front\n", block, false).unwrap();
        assert_eq!(
            fresh,
            (Change::Created, format!("front\n{START}\nnew\n{END}\n"))
        );
        // A second run changes nothing.
        assert_eq!(
            planned(Some(&fresh.1), "front\n", block, false).unwrap().0,
            Change::Unchanged
        );
        // Text outside the markers is kept byte for byte.
        let edited = format!("mine\n{START}\nold\n{END}\ntail");
        assert_eq!(
            planned(Some(&edited), "", block, false).unwrap(),
            (Change::Updated, format!("mine\n{START}\nnew\n{END}\ntail"))
        );
        // A guide without markers gains the block; a skill file is refused.
        assert_eq!(
            planned(Some("guide"), "", block, true).unwrap(),
            (Change::Updated, format!("guide\n\n{START}\nnew\n{END}\n"))
        );
        assert!(planned(Some("theirs"), "", block, false).is_err());
        for broken in [
            format!("{END}\n{START}\n"),
            format!("{START}\n"),
            format!("{START}\n{END}\n{START}\n{END}\n"),
        ] {
            assert!(planned(Some(&broken), "", block, true).is_err(), "{broken}");
        }
    }

    #[test]
    fn install_is_idempotent_and_refuses_an_unmanaged_skill_file() {
        let root = std::env::temp_dir().join(format!("spx-skills-install-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(GUIDE_FILE), "# Mine\n").unwrap();
        assert_eq!(
            install(&root).unwrap(),
            format!("created {SKILL_FILE}\nupdated {GUIDE_FILE}\n")
        );
        assert_eq!(
            install(&root).unwrap(),
            format!("unchanged {SKILL_FILE}\nunchanged {GUIDE_FILE}\n")
        );
        let skill = std::fs::read_to_string(root.join(SKILL_FILE)).unwrap();
        assert!(skill.starts_with("---\nname: semaprax\n"), "{skill}");
        assert!(std::fs::read_to_string(root.join(GUIDE_FILE))
            .unwrap()
            .starts_with("# Mine\n\n<!-- semaprax:skills:start -->\n## SEMAPRAX\n"));
        // An unmanaged skill file is refused before the guide is touched.
        std::fs::write(root.join(SKILL_FILE), "theirs\n").unwrap();
        std::fs::write(root.join(GUIDE_FILE), "# Mine\n").unwrap();
        assert!(install(&root).unwrap_err().starts_with(SKILL_FILE));
        assert_eq!(
            std::fs::read_to_string(root.join(GUIDE_FILE)).unwrap(),
            "# Mine\n"
        );
        // A target that changed after the plan was made is refused, and no
        // staged file stays behind.
        let guide = root.join(GUIDE_FILE);
        assert!(replace(&guide, Some("# Other\n"), "new").is_err());
        assert!(replace(&guide, None, "new").is_err());
        assert_eq!(std::fs::read_to_string(&guide).unwrap(), "# Mine\n");
        replace(&guide, Some("# Mine\n"), "new").unwrap();
        assert_eq!(std::fs::read_to_string(&guide).unwrap(), "new");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
