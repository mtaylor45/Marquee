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

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use marquee_drivers::plugin::{PluginProcess, SharedPlugin};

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

type PluginCache = Arc<Mutex<HashMap<String, SharedPlugin>>>;

/// Sink factory for real output: built-in drivers + plugins from
/// `settings.plugins` (processes are kept alive across shows).
pub fn driver_factory(project: project::Project) -> engine::SinkFactory {
    let cache: PluginCache = Default::default();
    Arc::new(move |devices: &[Device]| -> Box<dyn Sink> {
        match marquee_drivers::DriverHost::new(devices).with_builtin() {
            Ok(mut h) => {
                let specs = project.settings().map(|s| s.plugins).unwrap_or_default();
                let mut c = cache.lock().unwrap();
                for (name, spec) in specs {
                    let key = format!("plugin:{name}");
                    if !devices.iter().any(|d| d.driver == key) {
                        continue;
                    }
                    if !c.contains_key(&name) {
                        let args: Vec<&str> = spec.args.iter().map(String::as_str).collect();
                        match PluginProcess::spawn(&name, &spec.command, &args) {
                            Ok(p) => {
                                c.insert(name.clone(), SharedPlugin(Arc::new(Mutex::new(p))));
                            }
                            Err(e) => {
                                tracing::error!(plugin = name, error = %e, "plugin spawn failed");
                                continue;
                            }
                        }
                    }
                    h.register(&key, Box::new(c[&name].clone()));
                }
                drop(c);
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
