//! Protocol module — native (TOYOCOM/OBD1READ) framed protocol + ELM327 mode.
//!
//! See PROTOCOL.md at the repo root for the full reverse-engineered spec.

pub mod decode;
pub mod frame;
pub mod gauges;
pub mod opcodes;
pub mod tables;
