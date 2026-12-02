//! Marquee plugin SDK (Rust). See `docs/plugin-sdk.md`.
//!
//! ```no_run
//! use marquee_plugin_sdk::{serve, Plugin, Command};
//! use serde_json::{json, Value};
//!
//! struct Echo;
//! impl Plugin for Echo {
//!     fn describe(&mut self) -> Value { json!({"name": "echo", "version": "0.1.0"}) }
//!     fn apply(&mut self, device_id: &str, _address: &str, cmd: Command) {
//!         eprintln!("{device_id}: {cmd:?}");
//!     }
//! }
//! fn main() { serve(Echo).unwrap() }
//! ```

use std::io::{BufRead, Write};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Command {
    Frame {
        cells: Vec<Rgb>,
    },
    Keyframe {
        cells: Vec<Rgb>,
        transition_ms: u32,
    },
    Cue {
        level: u8,
        preset: Option<u32>,
        color: Rgb,
    },
    Blackout,
}

pub type RpcResult = Result<Value, String>;

/// Implement what your driver supports; defaults are no-ops.
pub trait Plugin {
    fn describe(&mut self) -> Value;
    fn apply(&mut self, device_id: &str, address: &str, cmd: Command);
    fn discover(&mut self, _timeout_ms: u64) -> RpcResult {
        Ok(json!([]))
    }
    fn pair(&mut self, _device: &Value, _params: &Value) -> RpcResult {
        Err("pairing not supported".into())
    }
    fn capabilities(&mut self, _device: &Value) -> RpcResult {
        Ok(json!({}))
    }
    fn open(&mut self, _device: &Value) -> RpcResult {
        Ok(json!({}))
    }
    fn close(&mut self, _device: &Value) -> RpcResult {
        Ok(json!({}))
    }
    fn snapshot(&mut self, _device: &Value) -> RpcResult {
        Ok(Value::Null)
    }
    fn restore(&mut self, _device: &Value, _state: &Value) -> RpcResult {
        Ok(json!({}))
    }
    fn health(&mut self, _device: &Value) -> RpcResult {
        Ok(json!({"ok": true}))
    }
    fn measure(&mut self, _device: &Value, _pattern: &Value) -> RpcResult {
        Err("measure not supported".into())
    }
}

/// Dispatch one request. Returns the response line (None for notifications).
pub fn handle<P: Plugin>(p: &mut P, line: &str) -> Option<String> {
    let req: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => return Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": e.to_string()}}).to_string()),
    };
    let id = req.get("id").cloned();
    let method = req["method"].as_str().unwrap_or("");
    let params = req.get("params").cloned().unwrap_or(Value::Null);
    let dev = params.get("device").cloned().unwrap_or(Value::Null);
    let res: RpcResult = match method {
        "describe" => Ok(p.describe()),
        "apply" => {
            match serde_json::from_value::<Command>(params["command"].clone()) {
                Ok(c) => p.apply(
                    params["device_id"].as_str().unwrap_or(""),
                    params["address"].as_str().unwrap_or(""),
                    c,
                ),
                Err(e) => eprintln!("bad apply: {e}"),
            }
            Ok(Value::Null)
        }
        "discover" => p.discover(params["timeout_ms"].as_u64().unwrap_or(3000)),
        "pair" => p.pair(&dev, &params["params"]),
        "capabilities" => p.capabilities(&dev),
        "open" => p.open(&dev),
        "close" => p.close(&dev),
        "snapshot" => p.snapshot(&dev),
        "restore" => p.restore(&dev, &params["state"]),
        "health" => p.health(&dev),
        "measure" => p.measure(&dev, &params["pattern"]),
        other => Err(format!("method not found: {other}")),
    };
    let id = id?;
    Some(
        match res {
            Ok(v) => json!({"jsonrpc": "2.0", "id": id, "result": v}),
            Err(e) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": e}}),
        }
        .to_string(),
    )
}

/// Serve forever on stdin/stdout.
pub fn serve<P: Plugin>(mut p: P) -> std::io::Result<()> {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(r) = handle(&mut p, &line) {
            writeln!(out, "{r}")?;
            out.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    struct T(Vec<Command>);
    impl Plugin for T {
        fn describe(&mut self) -> Value {
            json!({"name": "t"})
        }
        fn apply(&mut self, _: &str, _: &str, c: Command) {
            self.0.push(c);
        }
    }
    #[test]
    fn dispatch() {
        let mut t = T(vec![]);
        let r = handle(&mut t, r#"{"jsonrpc":"2.0","id":1,"method":"describe"}"#).unwrap();
        assert!(r.contains("\"name\":\"t\""));
        assert!(handle(&mut t, r#"{"jsonrpc":"2.0","method":"apply","params":{"device_id":"d","command":{"kind":"cue","level":50,"preset":2,"color":{"r":1,"g":2,"b":3}}}}"#).is_none());
        assert_eq!(
            t.0[0],
            Command::Cue {
                level: 50,
                preset: Some(2),
                color: Rgb { r: 1, g: 2, b: 3 }
            }
        );
        assert!(
            handle(&mut t, r#"{"jsonrpc":"2.0","id":2,"method":"nope"}"#)
                .unwrap()
                .contains("-32000")
        );
    }
}
