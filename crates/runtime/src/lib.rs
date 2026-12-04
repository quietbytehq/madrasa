//! What every long-running Madrasa server sets up first (the school server, the desktop
//! app when it is the school server, the Nexus hub):
//!
//! - [`memory`]: the allocator's memory is bounded (ADR 0012);
//! - [`attend`]: the doors stay attended while one request does long work (ADR 0013).

pub mod attend;
pub mod memory;

pub use attend::{keep_attended, Attended};
