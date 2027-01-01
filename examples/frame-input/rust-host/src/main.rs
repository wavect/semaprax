//! Replays a frame trace from standard input through the native update.

use std::collections::BTreeMap;
use std::error::Error;
use std::io::BufRead as _;

use semaprax_generated_native_rust_sdk::{
    exports, NativeRustSdkCallError, NativeRustSdkStatusClass,
};

#[derive(Clone, Copy)]
struct Frame {
    sequence: i64,
    elapsed_us: i64,
    delta_us: i64,
    mode: i64,
}

/// One session: the last accepted frame and the state it produced.
struct Session {
    sequence: i64,
    elapsed_us: i64,
    mode: i64,
    world: i64,
}

impl Session {
    const fn new() -> Self {
        Self {
            sequence: -1,
            elapsed_us: 0,
            mode: 0,
            world: 0,
        }
    }

    /// Runs the checked update. An error leaves the session as it was.
    fn submit(&mut self, frame: Frame) -> Result<i64, exports::Error> {
        let world = exports::update(
            self.sequence,
            self.elapsed_us,
            self.mode,
            frame.sequence,
            frame.elapsed_us,
            frame.delta_us,
            frame.mode,
            self.world,
        )?;
        *self = Self {
            sequence: frame.sequence,
            elapsed_us: frame.elapsed_us,
            mode: frame.mode,
            world,
        };
        Ok(world)
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut sessions = BTreeMap::new();
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        let (restore, fields) = match line.strip_prefix("restore ") {
            Some(fields) => (true, fields),
            None => (false, line.as_str()),
        };
        let values = fields
            .split(' ')
            .map(str::parse::<i64>)
            .collect::<Result<Vec<_>, _>>()?;
        let [id, first, second, third, fourth] = values[..] else {
            return Err(format!("expected five fields: {line}").into());
        };
        if restore {
            sessions.insert(
                id,
                Session {
                    sequence: first,
                    elapsed_us: second,
                    mode: third,
                    world: fourth,
                },
            );
            continue;
        }
        let session = sessions.entry(id).or_insert_with(Session::new);
        let before = session.world;
        match session.submit(Frame {
            sequence: first,
            elapsed_us: second,
            delta_us: third,
            mode: fourth,
        }) {
            Ok(world) => println!("{id} {world}"),
            Err(exports::Error::Call(NativeRustSdkCallError::Semantic {
                class: NativeRustSdkStatusClass::Contract,
                ..
            })) => {
                assert_eq!(session.world, before);
                println!("{id} refused");
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}
