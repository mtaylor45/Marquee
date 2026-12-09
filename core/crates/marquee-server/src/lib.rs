//! Marquee show server library (the `marquee` binary is a thin CLI over it).

pub mod api;
pub mod calendar;
pub mod demo;
pub mod ecosystems;
pub mod engine;
pub mod library;
pub mod ma;
pub mod mcp;
pub mod media;
pub mod plugins;
pub mod project;
pub mod setup;
pub mod showmode;
pub mod showrunner;
pub mod solar;
pub mod stats;
pub mod themes;
pub mod updates;
pub mod user_themes;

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

/// Sink factory for real output: built-in drivers + plugins (processes are
/// kept alive across shows). Connection parameters are merged into each
/// device's config here, at runtime, so secrets never sit in devices.json.
pub fn driver_factory(
    project: project::Project,
    plugins: plugins::PluginManager,
) -> engine::SinkFactory {
    Arc::new(move |devices: &[Device]| -> Box<dyn Sink> {
        let merged = project.devices_with_connections().unwrap_or_default();
        let devices: Vec<Device> = devices
            .iter()
            .map(|d| {
                merged
                    .iter()
                    .find(|m| m.id == d.id)
                    .cloned()
                    .unwrap_or_else(|| d.clone())
            })
            .collect();
        match marquee_drivers::DriverHost::new(&devices).with_builtin() {
            Ok(mut h) => {
                let mut names: Vec<&str> = devices
                    .iter()
                    .filter_map(|d| d.driver.strip_prefix("plugin:"))
                    .collect();
                names.sort();
                names.dedup();
                for name in names {
                    match plugins.get(name) {
                        Ok(p) => h.register(&format!("plugin:{name}"), Box::new(p)),
                        Err(e) => tracing::error!(plugin = name, error = %e, "plugin unavailable"),
                    }
                }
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
