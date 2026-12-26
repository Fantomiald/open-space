//! The link to a remote machine.

mod connection;
mod machines;
mod messages;
mod shapes;
#[cfg(test)]
pub(crate) mod tests;

pub use connection::{LinkOptions, MAX_SESSIONS, MachineLink, Timing};
pub use machines::{Answer, Dial, Machine, Machines, PairOptions, PrivateKey, Tls, post};
pub use messages::{from_machine, to_machine};
