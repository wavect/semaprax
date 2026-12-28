use std::io::{self, Read, Write};

fn main() {
    let mut source = String::new();
    io::stdin().read_to_string(&mut source).unwrap();
    let program = semaprax::check(&source, "compare.spx").expect("checked comparison");
    let bytes = semaprax::wasm::emit_module(&program).expect("raw scalar module");
    io::stdout().write_all(&bytes).unwrap();
}
