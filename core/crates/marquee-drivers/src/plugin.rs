//! Out-of-process plugin host (Plugin SDK v0).
//!
//! Plugins are executables speaking JSON-RPC 2.0, one JSON object per line
//! on stdin/stdout. Methods: `describe`, `discover`, `pair`, `capabilities`,
//! `open`, `close`, `apply`, `snapshot`, `restore`, `health`, `measure`.
//! `apply` is sent as a notification with a `deadline_ms` so a slow plugin
//! never blocks the scheduler; replies to requests are matched by id.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};

use marquee_model::Device;
use marquee_sched::OutputCommand;

use crate::{Driver, DriverError, Result};

type Pending = Arc<Mutex<HashMap<u64, std::sync::mpsc::Sender<Value>>>>;

pub struct PluginProcess {
    name: &'static str,
    child: Child,
    stdin: ChildStdin,
    next_id: u64,
    pending: Pending,
    pub events: Receiver<Value>,
}

impl PluginProcess {
    /// Spawn `cmd args…`. `name` is leaked once per plugin type to satisfy `Driver::name`.
    pub fn spawn(name: &str, cmd: &str, args: &[&str]) -> Result<Self> {
        let mut child = Command::new(cmd)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let pending: Pending = Default::default();
        let (ev_tx, ev_rx) = channel();
        let p = pending.clone();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(|l| l.ok()) {
                let Ok(v) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                match v.get("id").and_then(|i| i.as_u64()) {
                    Some(id) => {
                        if let Some(tx) = p.lock().unwrap().remove(&id) {
                            let _ = tx.send(v);
                        }
                    }
                    None => {
                        let _ = ev_tx.send(v);
                    }
                }
            }
        });
        Ok(Self {
            name: Box::leak(name.to_string().into_boxed_str()),
            child,
            stdin,
            next_id: 1,
            pending,
            events: ev_rx,
        })
    }

    fn write(&mut self, v: &Value) -> Result<()> {
        let mut s = v.to_string();
        s.push('\n');
        self.stdin.write_all(s.as_bytes())?;
        self.stdin.flush()?;
        Ok(())
    }

    pub fn call(&mut self, method: &str, params: Value, timeout: Duration) -> Result<Value> {
        let id = self.next_id;
        self.next_id += 1;
        let (tx, rx) = channel();
        self.pending.lock().unwrap().insert(id, tx);
        self.write(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        match rx.recv_timeout(timeout) {
            Ok(v) => {
                if let Some(e) = v.get("error") {
                    return Err(DriverError::Protocol(format!("{method}: {e}")));
                }
                Ok(v.get("result").cloned().unwrap_or(Value::Null))
            }
            Err(RecvTimeoutError::Timeout) => {
                self.pending.lock().unwrap().remove(&id);
                Err(DriverError::Protocol(format!("{method}: timeout")))
            }
            Err(e) => Err(DriverError::Protocol(e.to_string())),
        }
    }

    pub fn notify(&mut self, method: &str, params: Value) -> Result<()> {
        self.write(&json!({"jsonrpc": "2.0", "method": method, "params": params}))
    }
}

impl Drop for PluginProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

impl Driver for PluginProcess {
    fn name(&self) -> &'static str {
        self.name
    }
    fn open(&mut self, d: &Device) -> Result<()> {
        self.call("open", json!({"device": d}), Duration::from_secs(10))
            .map(|_| ())
    }
    fn apply(&mut self, d: &Device, cmd: &OutputCommand) -> Result<()> {
        self.notify(
            "apply",
            json!({"device_id": d.id, "address": d.address, "command": cmd}),
        )
    }
    fn close(&mut self, d: &Device) -> Result<()> {
        self.call("close", json!({"device": d}), Duration::from_secs(10))
            .map(|_| ())
    }
}

/// A plugin process shared across driver hosts (the engine builds a new
/// host per show; plugin sessions should survive that).
#[derive(Clone)]
pub struct SharedPlugin(pub Arc<Mutex<PluginProcess>>);

impl Driver for SharedPlugin {
    fn name(&self) -> &'static str {
        self.0.lock().map(|p| p.name).unwrap_or("plugin")
    }
    fn open(&mut self, d: &Device) -> Result<()> {
        self.0
            .lock()
            .map_err(|e| DriverError::Protocol(e.to_string()))?
            .open(d)
    }
    fn apply(&mut self, d: &Device, cmd: &OutputCommand) -> Result<()> {
        self.0
            .lock()
            .map_err(|e| DriverError::Protocol(e.to_string()))?
            .apply(d, cmd)
    }
    fn close(&mut self, d: &Device) -> Result<()> {
        self.0
            .lock()
            .map_err(|e| DriverError::Protocol(e.to_string()))?
            .close(d)
    }
}
