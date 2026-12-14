use crate::temp_dir::TempDir;
use semaprax::{ast::Program, codegen, wasm};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub(super) fn write_corpus(source: &str) -> (TempDir, PathBuf) {
    let dir = TempDir::new("language-corpus");
    let path = dir.join("corpus.spx");
    std::fs::write(&path, source).unwrap();
    (dir, path)
}

pub(super) fn run_native(program: &Program) -> Output {
    let dir = TempDir::new("language-native");
    let binary = dir.join(format!("program{}", std::env::consts::EXE_SUFFIX));
    codegen::build(program, &binary).unwrap();
    Command::new(binary).output().unwrap()
}

pub(super) fn verify_web(program: &Program, args: &[&str]) -> Output {
    let dir = TempDir::new("language-web");
    let web = dir.join("web");
    wasm::build_web(program, &web).unwrap();
    Command::new("node")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/verify-web.mjs"))
        .arg(web)
        .args(args)
        .output()
        .unwrap()
}
