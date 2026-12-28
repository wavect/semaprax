//! The instructions of a scalar form and the loop that runs them.

use super::loops::Carriers;

/// Registers of one frame. A `u8` names each, so no access needs a check.
pub(super) const REGISTERS: usize = 256;
const WORDS: usize = (super::MAX_CALL_DEPTH + 1) * REGISTERS;

/// One function or loop. Its registers are its parameters, then its literals, then what
/// it binds and computes.
#[derive(Debug)]
pub(in crate::interpreter) struct Form {
    pub(super) parameters: usize,
    pub(super) literals: Vec<u64>,
    pub(super) code: Vec<Op>,
    /// Frames that one activation counts as.
    pub(super) frames: usize,
}

/// What a run has to stay within.
#[derive(Clone, Copy)]
pub(super) struct Limits {
    pub(super) steps: u64,
    /// Calls that are active when the first function starts, itself included.
    pub(super) depth: usize,
    pub(super) max_depth: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Ran {
    pub(super) value: u64,
    pub(super) steps: u64,
    /// Stage work: one for each frame and each loop iteration.
    pub(super) units: u64,
}

/// Registers and return addresses, kept between runs.
#[derive(Default)]
pub(super) struct Machine {
    words: Vec<u64>,
    calls: Vec<Return>,
}

struct Return {
    form: usize,
    next: usize,
    base: usize,
}

const fn int(word: u64) -> i64 {
    word as i64
}

const fn small(word: u64) -> i32 {
    word as i32
}

fn float(word: u64) -> f64 {
    f64::from_bits(word)
}

/// The word of a checked result, or no answer at all.
macro_rules! checked {
    ($value:expr) => {
        match $value {
            Some(value) => value as u64,
            None => return None,
        }
    };
}

/// `Name(a, b) => word` computes a register from two. `Name Set Unless Loop`
/// compares two registers: into a register, as a branch taken when it is false,
/// and as the end of a loop, taken when it is true.
macro_rules! instructions {
    (
        compute { $($op:ident($a:ident, $b:ident) => $word:expr;)* }
        compare { $($compare:ident $set:ident $unless:ident $again:ident($x:ident, $y:ident) => $holds:expr;)* }
    ) => {
        #[derive(Clone, Copy, Debug)]
        pub(super) enum Op {
            $($op { to: u8, a: u8, b: u8 },)*
            $(
                $set { to: u8, a: u8, b: u8 },
                $unless { a: u8, b: u8, target: u32, held: u32, failed: u32 },
                $again { a: u8, b: u8, target: u32, held: u32, failed: u32 },
            )*
            Jump { target: u32, steps: u32 },
            /// Steps of code that several paths reach.
            Charge { steps: u32 },
            /// The first iteration of a loop.
            Enter,
            Call { form: u32, first: u8 },
            /// A self tail call: the frame starts again.
            Restart { first: u8, steps: u32 },
            Return { value: u8, steps: u32 },
            /// The end of a loop that is a form by itself.
            End { exit: u32, steps: u32 },
            /// Reads of the vectors around a loop.
            Length { to: u8, vector: u8 },
            Element { to: u8, vector: u8, index: u8 },
            RowLength { to: u8, vector: u8, index: u8 },
            Cell { to: u8, vector: u8, index: u8, column: u8 },
            Field { to: u8, vector: u8, index: u8, field: u8 },
            /// The source fails here.
            GiveUp,
        }

        #[derive(Clone, Copy, Debug)]
        pub(super) enum Compare { $($compare),* }

        impl Compare {
            pub(super) fn set(self, to: u8, a: u8, b: u8) -> Op {
                match self { $(Self::$compare => Op::$set { to, a, b }),* }
            }

            pub(super) fn unless(self, a: u8, b: u8, steps: u32) -> Op {
                match self {
                    $(Self::$compare => Op::$unless { a, b, target: 0, held: steps, failed: steps }),*
                }
            }

            pub(super) fn again(self, a: u8, b: u8, target: u32, steps: u32) -> Op {
                match self {
                    $(Self::$compare => Op::$again { a, b, target, held: steps, failed: steps }),*
                }
            }
        }

        impl Op {
            /// The steps on one way out of a comparison.
            pub(super) fn way(&mut self, holds: bool) -> Option<&mut u32> {
                match self {
                    $(Op::$unless { held, failed, .. } | Op::$again { held, failed, .. } => {
                        Some(if holds { held } else { failed })
                    })*
                    _ => None,
                }
            }

            pub(super) fn target(&mut self) -> Option<&mut u32> {
                match self {
                    $(Op::$unless { target, .. } => Some(target),)*
                    Op::Jump { target, .. } => Some(target),
                    _ => None,
                }
            }
        }

        impl Machine {
            /// Runs `forms[entry]`. `None` when the source would fail or would
            /// pass a limit: the run had no effect, so nothing is to be undone.
            pub(super) fn run(
                &mut self,
                forms: &[Form],
                entry: usize,
                arguments: &[u64],
                carriers: Carriers<'_>,
                limits: Limits,
            ) -> Option<Ran> {
                self.words.resize(WORDS, 0);
                self.calls.clear();
                let words = &mut self.words;
                let calls = &mut self.calls;
                let mut form = entry;
                let mut current = &forms[form];
                let (mut base, mut next) = (0, 0);
                let mut depth = limits.depth;
                let (mut steps, mut units) = (0u64, 1u64);
                words[..arguments.len()].copy_from_slice(arguments);
                let mut frame = window(words, base)?;
                current.place_literals(frame);
                loop {
                    let op = current.code[next];
                    next += 1;
                    match op {
                        $(Op::$op { to, a, b } => {
                            let ($a, $b) = (frame[a as usize], frame[b as usize]);
                            frame[to as usize] = $word;
                        })*
                        $(
                            Op::$set { to, a, b } => {
                                let ($x, $y) = (frame[a as usize], frame[b as usize]);
                                frame[to as usize] = u64::from($holds);
                            }
                            Op::$unless { a, b, target, held, failed } => {
                                let ($x, $y) = (frame[a as usize], frame[b as usize]);
                                if $holds {
                                    steps += u64::from(held);
                                } else {
                                    steps += u64::from(failed);
                                    next = target as usize;
                                }
                            }
                            Op::$again { a, b, target, held, failed } => {
                                let ($x, $y) = (frame[a as usize], frame[b as usize]);
                                if $holds {
                                    steps += u64::from(held);
                                    if steps > limits.steps {
                                        return None;
                                    }
                                    units += 1;
                                    next = target as usize;
                                } else {
                                    steps += u64::from(failed);
                                }
                            }
                        )*
                        Op::Jump { target, steps: more } => {
                            steps += u64::from(more);
                            next = target as usize;
                        }
                        Op::Charge { steps: more } => steps += u64::from(more),
                        Op::Enter => units += 1,
                        Op::Call { form: callee, first } => {
                            calls.push(Return { form, next, base });
                            form = callee as usize;
                            current = &forms[form];
                            depth += current.frames;
                            if depth >= limits.max_depth {
                                return None;
                            }
                            units += 1;
                            base += usize::from(first);
                            next = 0;
                            frame = window(words, base)?;
                            current.place_literals(frame);
                        }
                        Op::Restart { first, steps: more } => {
                            steps += u64::from(more);
                            if steps > limits.steps {
                                return None;
                            }
                            units += 1;
                            let first = usize::from(first);
                            frame.copy_within(first..first + current.parameters, 0);
                            next = 0;
                        }
                        Op::Return { value, steps: more } => {
                            steps += u64::from(more);
                            if steps > limits.steps {
                                return None;
                            }
                            let value = frame[value as usize];
                            let Some(back) = calls.pop() else {
                                return Some(Ran { value, steps, units });
                            };
                            frame[0] = value;
                            depth -= current.frames;
                            form = back.form;
                            current = &forms[form];
                            (next, base) = (back.next, back.base);
                            frame = window(words, base)?;
                        }
                        Op::End { exit, steps: more } => {
                            steps += u64::from(more);
                            if steps > limits.steps {
                                return None;
                            }
                            return Some(Ran {
                                value: u64::from(exit),
                                steps,
                                units,
                            });
                        }
                        Op::Length { to, vector } => {
                            frame[to as usize] = carriers.length(vector)?;
                        }
                        Op::Element { to, vector, index } => {
                            frame[to as usize] = carriers.element(vector, frame[index as usize])?;
                        }
                        Op::RowLength { to, vector, index } => {
                            frame[to as usize] =
                                carriers.row_length(vector, frame[index as usize])?;
                        }
                        Op::Cell {
                            to,
                            vector,
                            index,
                            column,
                        } => {
                            let (row, column) = (frame[index as usize], frame[column as usize]);
                            frame[to as usize] = carriers.cell(vector, row, column)?;
                        }
                        Op::Field {
                            to,
                            vector,
                            index,
                            field,
                        } => {
                            frame[to as usize] =
                                carriers.field(vector, frame[index as usize], field)?;
                        }
                        Op::GiveUp => return None,
                    }
                }
            }
        }
    };
}

fn window(words: &mut [u64], base: usize) -> Option<&mut [u64; REGISTERS]> {
    words.get_mut(base..base + REGISTERS)?.try_into().ok()
}

impl Machine {
    /// The registers of the first frame, after a run.
    pub(super) fn registers(&self) -> &[u64] {
        &self.words[..REGISTERS]
    }
}

impl Form {
    fn place_literals(&self, frame: &mut [u64; REGISTERS]) {
        let first = self.parameters;
        frame[first..first + self.literals.len()].copy_from_slice(&self.literals);
    }
}

// An `i64`, an `i32` with its sign, `usize`, `u8` and `char` are their value in
// a word, `bool` is zero or one, and `f64` its bits.
instructions! {
    compute {
        Copy(a, _b) => a;
        AddI64(a, b) => checked!(int(a).checked_add(int(b)));
        SubI64(a, b) => checked!(int(a).checked_sub(int(b)));
        MulI64(a, b) => checked!(int(a).checked_mul(int(b)));
        DivI64(a, b) => checked!(int(a).checked_div(int(b)));
        RemI64(a, b) => checked!(int(a).checked_rem(int(b)));
        NegI64(a, _b) => checked!(int(a).checked_neg());
        AddI32(a, b) => checked!(small(a).checked_add(small(b)).map(i64::from));
        SubI32(a, b) => checked!(small(a).checked_sub(small(b)).map(i64::from));
        MulI32(a, b) => checked!(small(a).checked_mul(small(b)).map(i64::from));
        DivI32(a, b) => checked!(small(a).checked_div(small(b)).map(i64::from));
        RemI32(a, b) => checked!(small(a).checked_rem(small(b)).map(i64::from));
        NegI32(a, _b) => checked!(small(a).checked_neg().map(i64::from));
        AddUsize(a, b) => checked!(a.checked_add(b));
        SubUsize(a, b) => checked!(a.checked_sub(b));
        MulUsize(a, b) => checked!(a.checked_mul(b));
        DivUsize(a, b) => checked!(a.checked_div(b));
        RemUsize(a, b) => checked!(a.checked_rem(b));
        AddU8(a, b) => checked!((a as u8).checked_add(b as u8));
        SubU8(a, b) => checked!((a as u8).checked_sub(b as u8));
        MulU8(a, b) => checked!((a as u8).checked_mul(b as u8));
        AddF64(a, b) => (float(a) + float(b)).to_bits();
        SubF64(a, b) => (float(a) - float(b)).to_bits();
        MulF64(a, b) => (float(a) * float(b)).to_bits();
        DivF64(a, b) => (float(a) / float(b)).to_bits();
        NegF64(a, _b) => (-float(a)).to_bits();
        Not(a, _b) => a ^ 1;
        BitAnd(a, b) => a & b;
        BitOr(a, b) => a | b;
        BitXor(a, b) => a ^ b;
        F64FromI64(a, _b) => (int(a) as f64).to_bits();
        // Both ways the values that fit are those that are not negative.
        SameSign(a, _b) => checked!((int(a) >= 0).then_some(a));
        U8FromI64(a, _b) => checked!(u8::try_from(int(a)).ok());
    }
    compare {
        LessInt SetLessInt UnlessLessInt AgainLessInt(a, b) => int(a) < int(b);
        AtMostInt SetAtMostInt UnlessAtMostInt AgainAtMostInt(a, b) => int(a) <= int(b);
        LessWord SetLessWord UnlessLessWord AgainLessWord(a, b) => a < b;
        AtMostWord SetAtMostWord UnlessAtMostWord AgainAtMostWord(a, b) => a <= b;
        Same SetSame UnlessSame AgainSame(a, b) => a == b;
        Differ SetDiffer UnlessDiffer AgainDiffer(a, b) => a != b;
        LessFloat SetLessFloat UnlessLessFloat AgainLessFloat(a, b) => float(a) < float(b);
        AtMostFloat SetAtMostFloat UnlessAtMostFloat AgainAtMostFloat(a, b) => float(a) <= float(b);
        SameFloat SetSameFloat UnlessSameFloat AgainSameFloat(a, b) => float(a) == float(b);
        DifferFloat SetDifferFloat UnlessDifferFloat AgainDifferFloat(a, b) => float(a) != float(b);
        True SetTrue UnlessTrue AgainTrue(a, _b) => a != 0;
    }
}
