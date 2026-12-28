//! The browser playground's compiler (`docs/PLAYGROUND-V1.md`).
//!
//! One request goes in and one answer comes out, both JSON. The module imports
//! nothing, so a program that runs here reaches no file, network, process or
//! environment. Its clock is the number that the request carries.

mod abi;
mod request;

pub use request::answer;
