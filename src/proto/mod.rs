//! Wire protocol support: the native CRC-framed protocol (`frame`, `decode`)
//! and the type-1 13-byte OBD1READ stream (`type1`). The vendor’s ELM327
//! format is documented, not implemented here.
//!
//! See PROTOCOL.md at the repo root for the full reverse-engineered spec.

pub mod decode;
pub mod frame;
pub mod gauges;
pub mod opcodes;
pub mod tables;
pub mod type1;
