//! Out-of-process plugin manager shared by the output engine and the API
//! (which needs plugins for pairing and discovery, e.g. Caséta).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, Result};
use serde_json::Value;

use marquee_drivers::plugin::{PluginProcess, SharedPlugin};

use crate::project::{PluginSpec, Project};

#[derive(Clone)]
pub struct PluginManager {
    project: Project,
    cache: Arc<Mutex<HashMap<String, SharedPlugin>>>,
}

/// Where the bundled plugins live (`MARQUEE_DRIVERS`, else `./drivers`).
fn drivers_dir() -> PathBuf {
    std::env::var("MARQUEE_DRIVERS")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("drivers"))
}

/// Built-in command lines for the bundled plugins; `settings.plugins` overrides.
pub fn bundled_spec(name: &str) -> Option<PluginSpec> {
    let d = drivers_dir();
    let (cmd, script) = match name {
        "leap" => ("python3", d.join("leap/marquee_leap.py")),
        "ha-entity" => ("python3", d.join("ha-entity/marquee_ha_entity.py")),
        "lumitunes" => ("node", d.join("lumitunes/index.ts")),
        _ => return None,
    };
    Some(PluginSpec {
        command: cmd.into(),
        args: vec![script.to_string_lossy().into_owned()],
    })
}

impl PluginManager {
    pub fn new(project: Project) -> Self {
        Self {
            project,
            cache: Default::default(),
        }
    }

    pub fn get(&self, name: &str) -> Result<SharedPlugin> {
        let mut c = self.cache.lock().unwrap();
        if let Some(p) = c.get(name) {
            return Ok(p.clone());
        }
        let spec = self
            .project
            .settings()?
            .plugins
            .get(name)
            .cloned()
            .or_else(|| bundled_spec(name))
            .ok_or_else(|| anyhow!("no plugin configured for {name}"))?;
        let args: Vec<&str> = spec.args.iter().map(String::as_str).collect();
        let p = SharedPlugin(Arc::new(Mutex::new(PluginProcess::spawn(
            name,
            &spec.command,
            &args,
        )?)));
        c.insert(name.to_string(), p.clone());
        Ok(p)
    }

    /// Blocking JSON-RPC call (run from `spawn_blocking`).
    pub fn call(
        &self,
        name: &str,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value> {
        let p = self.get(name)?;
        let mut g = p.0.lock().map_err(|e| anyhow!(e.to_string()))?;
        Ok(g.call(method, params, timeout)?)
    }
}
