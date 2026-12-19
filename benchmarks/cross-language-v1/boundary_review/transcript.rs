//! Host-only bridge to the library's opt-in stdout-transcript profile.
//! The ordinary scalar CLI correctly refuses stdout with SPX-B103.
use std::path::PathBuf;
fn main() {
    let path = PathBuf::from(std::env::args_os().nth(1).expect("source"));
    let source = std::fs::read_to_string(&path).expect("source bytes");
    let program = semaprax::parse(&source, &path).expect("source grammar");
    let diagnostics = semaprax::verify::verify(&program);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let generated = semaprax::codegen::emit_c_with_stdout_transcript(&program)
        .expect("stdout transcript admission");
    println!("{generated}");
    print!(
        "{}",
        r#"
#include <stdio.h>
int main(void) {
    struct spx_stdout_transcript_result_v1 observed;
    memset(&observed, 0xa5, sizeof(observed));
    if (!spx_stdout_transcript_run_v1(&observed)) {
        if (observed.transcript_length != 0) return 20;
        for (size_t i = 0; i < sizeof(observed.transcript); ++i)
            if (observed.transcript[i] != 0) return 21;
        return 1;
    }
    if (observed.transcript_length > sizeof(observed.transcript)) return 22;
    if (fwrite(observed.transcript, 1, observed.transcript_length, stdout)
            != observed.transcript_length || fflush(stdout)) return 23;
    return observed.value == 0 ? 0 : 24;
}
"#
    );
}
