//! Output scheduler.
//!
//! One master timeline (monotonic, anchored to audio). For each device, an
//! event at timeline time `t` is *sent* at
//! `anchor + t − device_latency − transition` so it becomes visible on `t`.
//! Rate limits are token buckets per device **and** per shared resource
//! (`bridge_id`), and every device queue is latest-wins: a stale command is
//! replaced, never queued behind.

pub mod bucket;
pub mod clock;
pub mod executor;

pub use bucket::TokenBucket;
pub use clock::TimelineClock;
pub use executor::{Executor, OutputCommand, PlannedSend, SendRecord, Sink};
