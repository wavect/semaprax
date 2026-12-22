//! `semaprax skills`: installed, authority-free agent guidance.

use semaprax::diagnostic::Diagnostic;
use semaprax::installed_guidance::{installed_skill, InstalledSkill};

/// The short generated language skill, `skills get language --text`.
const LANGUAGE_SKILL: &str = include_str!("../../skills/semaprax/SKILL.md");

pub(crate) struct SkillsGet {
    skill: InstalledSkill,
    text: bool,
}

pub(crate) fn parse(args: &[String]) -> Result<SkillsGet, u8> {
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
    Ok(SkillsGet { skill, text })
}

pub(crate) fn run(request: SkillsGet, report: impl Fn(&[Diagnostic]) -> u8) -> Result<(), u8> {
    if request.text {
        print!("{LANGUAGE_SKILL}");
        return Ok(());
    }
    let guidance = installed_skill(request.skill).map_err(|errors| report(&errors))?;
    print!("{}", guidance.to_json());
    Ok(())
}

fn usage<T>() -> Result<T, u8> {
    eprintln!(
        "skills requires exactly get <agent|language|graph|stdlib|packages|effects> or get language --text"
    );
    Err(2)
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
        ] {
            assert!(parse(&strings(malformed)).is_err(), "{malformed:?}");
        }
    }
}
