//! P2P prototype: wire protocol, session logic and transport.
//!
//! This crate is outside the simulation core. The core crates never depend on
//! it, and the dependency firewall enforces that.

pub mod clock;
pub mod impair;
pub mod protocol;
pub mod session;
pub mod track;
pub mod transport;
