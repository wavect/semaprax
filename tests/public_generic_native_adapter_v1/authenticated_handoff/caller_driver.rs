//! Render both generated-caller probes from the same expected field order.
//! Movement controls use exit 42 so the parent can distinguish a bad result
//! from an assertion failure elsewhere in the provider or driver.
use crate::public_generic_package::field_name;
use semaprax::public_generic_consumer::rust_calling::RecordShape;
use std::{fs, path::Path};

enum Check {
    Identity,
    Movement { swap: bool },
    Refusal(u8),
}

pub(super) struct Driver {
    input: [String; 2],
    output: [String; 2],
    mode: u8,
    guard: bool,
    check: Check,
}

impl Driver {
    pub(super) fn new(input: &RecordShape, output: &RecordShape, mode: u8, guard: bool) -> Self {
        let names = |shape: &RecordShape| {
            assert_eq!(shape.fields.len(), 2);
            std::array::from_fn(|i| field_name(&shape.fields[i].identity))
        };
        Self {
            input: names(input),
            output: names(output),
            mode,
            guard,
            check: Check::Identity,
        }
    }

    pub(super) fn movement(mut self, swap: bool) -> Self {
        self.check = Check::Movement { swap };
        self
    }

    pub(super) fn refusal(mut self, status: u8) -> Self {
        self.check = Check::Refusal(status);
        self
    }

    fn checks(&self, mut source: String, render: impl Fn(usize, usize, bool) -> String) -> String {
        for (index, token) in ["@CHECK0@", "@CHECK1@"].into_iter().enumerate() {
            assert_eq!(source.matches(token).count(), 1, "driver slot {token}");
            let expected = match self.check {
                Check::Movement { swap: true } => 1 - index,
                _ => index,
            };
            source = source.replace(
                token,
                &render(
                    index,
                    expected,
                    matches!(self.check, Check::Movement { .. }),
                ),
            );
        }
        source
    }

    pub(super) fn write_c(&self, root: &Path, frame: Option<&[u8]>) {
        let refusal = match self.check {
            Check::Refusal(status) => format!("#define EXPECT_REFUSAL {status}\n"),
            _ => String::new(),
        };
        let mut source = format!("#define MODE {}\n{refusal}#define EXPECT_CALL_STATUS {}\n#define INPUT0 {}\n#define INPUT1 {}\n#define OUTPUT0 {}\n#define OUTPUT1 {}\n{}",
            self.mode, if self.guard { 0 } else { 11 }, self.input[0], self.input[1], self.output[0], self.output[1], include_str!("same_subject_c.c"));
        if let Some(frame) = frame {
            source = source.replace(
                "/* CANONICAL_FRAME */",
                &super::super::array("expected_frame", frame),
            );
        } else {
            assert_ne!(self.mode, 1, "accepted C calls need a canonical frame");
        }
        let source = self.checks(source, |index, expected, movement| {
            let bytes = ["first", "second"][expected];
            if movement {
                format!("if (output.OUTPUT{index}.len != sizeof({bytes}) || memcmp(output.OUTPUT{index}.data, {bytes}, sizeof({bytes})) != 0) return 42;")
            } else {
                format!("assert(output.OUTPUT{index}.len == sizeof({bytes}) && memcmp(output.OUTPUT{index}.data, {bytes}, sizeof({bytes})) == 0);")
            }
        });
        fs::write(root.join("driver.c"), source).unwrap();
    }

    pub(super) fn write_cxx(&self, root: &Path) {
        let refusal = match self.check {
            Check::Refusal(status) => status,
            _ => 14,
        };
        let source = include_str!("same_subject_cxx.cpp")
            .replace("@MODE@", &self.mode.to_string())
            .replace("@GUARD@", &self.guard.to_string())
            .replace("@REFUSAL@", &refusal.to_string())
            .replace("@INPUT0@", &self.input[0])
            .replace("@INPUT1@", &self.input[1])
            .replace("@OUTPUT0@", &self.output[0])
            .replace("@OUTPUT1@", &self.output[1]);
        let source = self.checks(source, |index, expected, movement| {
            let field = &self.output[index];
            let bytes = ["1, 7, 13", "2, 11, 17, 23"][expected];
            if movement {
                format!("if (to_owned(last.{field}()) != std::vector<std::uint8_t>({{{bytes}}})) return 42;")
            } else {
                format!("assert(to_owned(last.{field}()) == std::vector<std::uint8_t>({{{bytes}}}));")
            }
        });
        fs::write(root.join("driver.cpp"), source).unwrap();
    }
}
