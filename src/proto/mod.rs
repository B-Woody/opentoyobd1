//! Protocol module — native (TOYOCOM/OBD1READ) framed protocol + ELM327 mode.
//!
//! See PROTOCOL.md at the repo root for the full reverse-engineered spec.

pub mod frame;
pub mod tables;
pub mod opcodes;
