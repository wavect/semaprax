//! Calculator review input and its initial real bare Git publication fixture.
use semaprax::project::{with_authenticated_project, ProjectRevision};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Arc;

#[path = "temp_dir.rs"]
mod temp_dir;
use temp_dir::TempDir;

pub(crate) const BRANCH: &str = "refs/heads/review";
const PATHS: [&str; 4] = [
    "semaprax.toml",
    "src/app.spx",
    "src/core.spx",
    "src/tests.spx",
];

pub(crate) struct GitOptions<'a> {
    pub(crate) executable: PathBuf,
    pub(crate) object_format: &'a str,
    pub(crate) full_failure_output: bool,
}

pub(crate) struct Fixture {
    pub(crate) root: TempDir,
    pub(crate) git: PathBuf,
    pub(crate) repo: PathBuf,
    pub(crate) base: String,
    pub(crate) tree: String,
    pub(crate) revision: Arc<ProjectRevision>,
    pub(crate) original: BTreeMap<String, Vec<u8>>,
    full_failure_output: bool,
}

impl Fixture {
    #[allow(dead_code, reason = "the graph workflow customizes the fixture")]
    pub(crate) fn new(label: &str, select_git: impl FnOnce() -> PathBuf) -> Self {
        Self::with_project(
            label,
            |_| {},
            || GitOptions {
                executable: select_git(),
                object_format: "sha256",
                full_failure_output: false,
            },
        )
    }

    pub(crate) fn with_project<'a>(
        label: &str,
        edit_source: impl FnOnce(&Path),
        select_git: impl FnOnce() -> GitOptions<'a>,
    ) -> Self {
        let root = TempDir::new(label);
        fs::create_dir(root.join("src")).unwrap();
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/calculator-project");
        for path in PATHS {
            fs::copy(example.join(path), root.join(path)).unwrap();
        }
        edit_source(&root);
        let manifest = root.join("semaprax.toml");
        let admitted =
            with_authenticated_project(&manifest, |snapshot| Ok(snapshot.retain_revision()))
                .unwrap();
        fs::write(&manifest, admitted.manifest().to_canonical_toml()).unwrap();
        for source in admitted.sources() {
            fs::write(root.join(source.path()), source.source()).unwrap();
        }
        let revision =
            with_authenticated_project(&manifest, |snapshot| Ok(snapshot.retain_revision()))
                .unwrap();
        let original = PATHS
            .into_iter()
            .map(|path| (path.to_owned(), fs::read(root.join(path)).unwrap()))
            .collect();

        let GitOptions {
            executable: git,
            object_format,
            full_failure_output,
        } = select_git();
        let repo = root.join("published.git");
        let output = git_command(&git)
            .args([
                "-c",
                "init.templateDir=",
                "init",
                "--bare",
                &format!("--object-format={object_format}"),
            ])
            .arg(&repo)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        // Keep the host-selected repository inside the minimal config grammar.
        let config = match object_format {
            "sha1" => "[core]\nrepositoryformatversion = 0\nbare = true\n",
            "sha256" => "[core]\nrepositoryformatversion = 1\nbare = true\n[extensions]\nobjectformat = sha256\n",
            _ => panic!("unsupported fixture object format"),
        };
        fs::write(repo.join("config"), config).unwrap();
        let mut fixture = Self {
            root,
            git,
            repo,
            base: String::new(),
            tree: String::new(),
            revision,
            original,
            full_failure_output,
        };
        let sources = fixture.tree(
            fixture
                .revision
                .sources()
                .iter()
                .map(|source| {
                    (
                        "100644",
                        source.path().strip_prefix("src/").unwrap().to_owned(),
                        fixture.object("blob", source.source().as_bytes()),
                    )
                })
                .collect(),
        );
        let manifest = fixture.object(
            "blob",
            fixture.revision.manifest().to_canonical_toml().as_bytes(),
        );
        let keep = fixture.object("blob", b"unrelated executable entry\n");
        fixture.tree = fixture.tree(vec![
            ("40000", "src".into(), sources),
            ("100644", "semaprax.toml".into(), manifest),
            ("100755", "keep.sh".into(), keep),
        ]);
        fixture.base = fixture.object(
            "commit",
            format!("tree {}\nauthor Host <host@example.invalid> 1 +0000\ncommitter Host <host@example.invalid> 1 +0000\n\nOriginal\n", fixture.tree).as_bytes(),
        );
        fixture.run(&["update-ref", BRANCH, &fixture.base], &[]);
        fixture
    }

    pub(crate) fn manifest(&self) -> PathBuf {
        self.root.join("semaprax.toml")
    }

    pub(crate) fn run(&self, args: &[&str], input: &[u8]) -> Vec<u8> {
        let mut command = git_command(&self.git);
        command
            .args([
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "core.logAllRefUpdates=false",
            ])
            .arg(format!("--git-dir={}", self.repo.display()))
            .args(args);
        let output = command_with_input(&mut command, input);
        if self.full_failure_output {
            assert!(output.status.success(), "{output:?}");
        } else {
            assert!(
                output.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        output.stdout
    }

    pub(crate) fn object(&self, kind: &str, bytes: &[u8]) -> String {
        String::from_utf8(self.run(&["hash-object", "-w", "--stdin", "-t", kind], bytes))
            .unwrap()
            .trim_end()
            .to_owned()
    }

    fn tree(&self, mut entries: Vec<(&str, String, String)>) -> String {
        entries.sort_by_key(|(mode, name, _)| {
            format!("{name}{}", if *mode == "40000" { "/" } else { "\0" })
        });
        let mut bytes = Vec::new();
        for (mode, name, oid) in entries {
            bytes.extend_from_slice(format!("{mode} {name}\0").as_bytes());
            for index in (0..oid.len()).step_by(2) {
                bytes.push(u8::from_str_radix(&oid[index..index + 2], 16).unwrap());
            }
        }
        self.object("tree", &bytes)
    }

    pub(crate) fn head(&self) -> String {
        String::from_utf8(self.run(&["rev-parse", BRANCH], &[]))
            .unwrap()
            .trim_end()
            .to_owned()
    }

    pub(crate) fn unchanged(&self) {
        for (path, bytes) in &self.original {
            assert_eq!(fs::read(self.root.join(path)).unwrap(), *bytes, "{path}");
        }
        assert!(!self.root.join(".semaprax-workspace").exists());
    }
}

fn git_command(git: &Path) -> Command {
    let mut command = Command::new(git);
    command
        .env_clear()
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null");
    command
}

fn command_with_input(command: &mut Command, input: &[u8]) -> Output {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    if input.is_empty() {
        drop(stdin);
        return child.wait_with_output().unwrap();
    }
    // Drain both output pipes while writing so a full pipe cannot block input.
    std::thread::scope(|scope| {
        let write = scope.spawn(move || stdin.write_all(input));
        let output = child.wait_with_output();
        write.join().unwrap().unwrap();
        output.unwrap()
    })
}
