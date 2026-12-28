//! The interpreter measures the depth of a run against a 64 MiB stack
//! (`src/interpreter/evaluation_stack.rs`). The linker's default is 1 MiB.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32") {
        println!("cargo:rustc-cdylib-link-arg=-zstack-size=67108864");
    }
}
