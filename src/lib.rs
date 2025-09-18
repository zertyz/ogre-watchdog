//! ogre-watchdog: a portable watchdog for high-throughput services.
//!
//! - **Portable** (Linux + Windows): single code path using an internal watchdog thread.
//! - **Fast**: per-work tracking is O(1). Watchdog loop makes one time read per tick, reuses buffers.
//! - **Fail-fast**: when health drops below a threshold, run a *supervised final callback*
//!   to `std::process::exit(EXIT_CODE)` unconditionally.

mod watchdog;
pub use watchdog::*;
