//! Print the compiler's complete unmetered C file for one trusted local input.
use std::{env, fs, path::Path};

fn main() {
    let path = env::args_os().nth(1).expect("one source path");
    let path = Path::new(&path);
    let source = fs::read_to_string(path).unwrap();
    let ast = semaprax::parse(&source, path).unwrap();
    print!("{}", semaprax::codegen::emit_c(&ast).unwrap());
}
