//! Bounded PCM WAV package execution and independent decoder conformance.
use super::{packages, run_examples_and_conformance};

#[test]
fn audio_executes_on_all_three_backends() {
    run_examples_and_conformance(
        packages()
            .into_iter()
            .filter(|package| package.module == "std.audio")
            .collect(),
    );
}

#[test]
fn wav_fixture_matches_python_wave() {
    // Read the exact array that known_answer compares byte-for-byte to write_wav.
    let source = include_str!("../../../std/audio/src/tests.spx");
    let (_, main) = source.split_once("fn main() -> i64").unwrap();
    let (_, start) = main.split_once("let raw = [").unwrap();
    let (array, _) = start.split_once("];").unwrap();
    let raw = array.split(',').map(|value| {
        value
            .trim()
            .strip_suffix("u8")
            .unwrap()
            .parse::<u8>()
            .unwrap()
            .to_string()
    });
    let script = r#"
import io, sys, wave
raw = bytes(map(int, sys.argv[1:]))
with wave.open(io.BytesIO(raw), 'rb') as wav:
    assert (wav.getnchannels(), wav.getsampwidth(), wav.getframerate(), wav.getnframes()) == (1, 2, 8000, 4)
    frames = wav.readframes(4)
    assert frames == bytes.fromhex("0000 e803 18fc 0080")
rebuilt = io.BytesIO()
with wave.open(rebuilt, 'wb') as wav:
    wav.setparams((1, 2, 8000, 4, 'NONE', 'not compressed'))
    wav.writeframes(frames)
assert rebuilt.getvalue() == raw
"#;
    let output = std::process::Command::new("python3")
        .args(["-I", "-B", "-c", script])
        .args(raw)
        .output()
        .expect("python3 runs the independent WAV oracle");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
