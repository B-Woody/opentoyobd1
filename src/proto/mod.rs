//! Native framed protocol. The vendor’s separate type-1 and ELM327 formats are documented, not implemented here.
//!
//! See PROTOCOL.md at the repo root for the full reverse-engineered spec.

pub mod decode;
pub mod frame;
pub mod gauges;
pub mod opcodes;
pub mod tables;
