//! Every release tag the install pages pin is the newest release recorded in
//! `packaging/channels.json`, and the README leads with the installer.

use std::path::Path;

const PAGES: [&str; 3] = [
    "README.md",
    "docs/INSTALL.md",
    "handbook/getting-started/install.md",
];
/// What precedes a pinned version in an install command, link or file name.
const PINS: [&str; 8] = [
    "TAG=v",
    "$Tag = \"v",
    "semaprax-v",
    "releases/tag/v",
    "releases/download/v",
    "--version v",
    "-Version v",
    "--tag v",
];

fn read(path: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
        .unwrap()
        .replace("\r\n", "\n")
}

fn version(text: &str) -> Option<(u64, u64, u64)> {
    let mut parts = text
        .split(|c: char| !c.is_ascii_digit())
        .map(|part| part.parse::<u64>().ok());
    Some((parts.next()??, parts.next()??, parts.next()??))
}

/// Dated history keeps the versions it was measured with.
fn current(mut text: &str) -> String {
    let mut output = String::new();
    while let Some((before, rest)) = text.split_once("<!-- release-claims: history-begin -->") {
        output.push_str(before);
        text = rest
            .split_once("<!-- release-claims: history-end -->")
            .expect("closed history region")
            .1;
    }
    output.push_str(text);
    output
}

#[test]
fn pinned_install_versions_are_the_newest_recorded_release() {
    let channels: serde_json::Value =
        serde_json::from_str(&read("packaging/channels.json")).unwrap();
    let newest = channels["releases"]
        .as_object()
        .unwrap()
        .keys()
        .map(|tag| version(&tag[1..]).unwrap())
        .max()
        .unwrap();
    let mut pins = 0;
    for page in PAGES {
        let text = current(&read(page));
        for pin in PINS {
            for (at, _) in text.match_indices(pin) {
                let Some(found) = version(&text[at + pin.len()..]) else {
                    continue;
                };
                assert_eq!(found, newest, "{page} pins another release near `{pin}`");
                pins += 1;
            }
        }
    }
    assert!(pins >= 10, "only {pins} pinned versions were found");
}

#[test]
fn readme_leads_with_the_one_command_installer() {
    let readme = read("README.md");
    let start = &readme[readme.find("\n## Get started\n").unwrap()..];
    let one_line =
        "curl -fsSL https://github.com/wavect/semaprax/releases/latest/download/install.sh | sh\n";
    let first_block = start.split_once("```").unwrap().1;
    assert!(first_block.starts_with(&format!("sh\n{one_line}")));
    let manual = start.find("### Install by hand").unwrap();
    assert!(start[manual..].contains("SHA256SUMS"));
    let handbook = read("handbook/getting-started/install.md");
    assert!(handbook.find(one_line).unwrap() < handbook.find("SHA256SUMS").unwrap());
}
