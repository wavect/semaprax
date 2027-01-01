# Integer PCM and WAV

Add `std.audio = "^0.1.0"` under `[dependencies]` in an
`owned-data-api.v1` project. The [attention cue](src/examples.spx)
generates 100 ms of samples, writes a WAV in memory and checks every
sample after reading it back. The caller supplies all bytes and decides
whether to play or store them.

- `pcm_layout(pcm, rate, channels, bits, max_frames, max_bytes)` checks
  interleaved integer samples. Mono and stereo support 8 through 192 kHz,
  unsigned 8-bit and signed little-endian 16, 24 or 32-bit samples.
- `read_wav(wav, max_frames, max_bytes)` returns a `Layout`. Check for a
  zero `fault` before using the range from `offset` to `offset + length`
  in the original bytes. Duration in microseconds rounds down. A frame
  contains one sample per channel.
- `write_wav` takes the same arguments as `pcm_layout` and returns
  `Content` with a 44-byte header, unchanged PCM and a zero pad byte for
  odd payloads. On failure the output is empty.

Both ceilings may range from 0 to 65,536 inclusive. The byte ceiling
counts PCM only. The reader accepts at most 131,072 container bytes
and 128 chunks. It requires a single 16-byte PCM format chunk before a
single data chunk, consistent sizes and rates, and zero padding. It
skips well-formed unknown chunks. Empty PCM is a valid zero-frame clip.

| Fault | Meaning |
| --- | --- |
| 0 | Success |
| 1 | Malformed RIFF or inconsistent header |
| 2 | Invalid or exceeded limit |
| 3 | Unsupported format |
| 4 | Incomplete frame |

Run `semaprax test std/audio --max-steps 160000000` from the repository root.
The [conformance tests](src/tests.spx) include truncation and padding cases.
The [host oracle](../../tests/project/standard_library/audio.rs) reads the same
four-sample fixture with Python's `wave` module and rebuilds it byte for byte.
