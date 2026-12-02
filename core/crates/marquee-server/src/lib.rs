//! Marquee show server library (the `marquee` binary is a thin CLI over it).

pub mod api;
pub mod calendar;
pub mod demo;
pub mod engine;
pub mod ma;
pub mod mcp;
pub mod project;
pub mod showrunner;
pub mod solar;
pub mod stats;

use std::sync::Arc;

use marquee_model::Device;
use marquee_sched::{OutputCommand, Sink};

/// Sink that only logs (dry-run / CI).
pub struct LogSink;

impl Sink for LogSink {
    fn send(&mut self, device: &str, cmd: &OutputCommand) -> Result<(), String> {
        tracing::debug!(device, ?cmd, "dry-run send");
        Ok(())
    }
}

/// Sink factory for real output: built-in drivers + configured plugins.
pub fn driver_factory() -> engine::SinkFactory {
    Arc::new(|devices: &[Device]| -> Box<dyn Sink> {
        match marquee_drivers::DriverHost::new(devices).with_builtin() {
            Ok(mut h) => {
                for (id, e) in h.open_all() {
                    tracing::warn!(device = id, error = e, "open failed");
                }
                Box::new(h)
            }
            Err(e) => {
                tracing::error!(error = %e, "driver host init failed; falling back to dry-run");
                Box::new(LogSink)
            }
        }
    })
}

pub fn dry_run_factory() -> engine::SinkFactory {
    Arc::new(|_: &[Device]| -> Box<dyn Sink> { Box::new(LogSink) })
}
