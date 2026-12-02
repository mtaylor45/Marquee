//! Spawn a Python plugin through the SDK and drive it over JSON-RPC.

use std::time::Duration;

use marquee_drivers::plugin::PluginProcess;
use marquee_drivers::Driver;
use marquee_model::{Capability, Device, Rgb, Tier, TimingProfile};
use marquee_sched::OutputCommand;

const PLUGIN: &str = r#"
import sys
from marquee_sdk import Plugin, serve
class Echo(Plugin):
    name = "echo"
    def apply(self, device_id, address, cmd):
        print(f"{device_id} {cmd.kind} {cmd.level_pct()}", file=sys.stderr)
    def open(self, device):
        return {"opened": device["id"]}
serve(Echo())
"#;

#[test]
fn python_plugin_roundtrip() {
    if std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("python3 not available; skipping");
        return;
    }
    let sdk = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../sdk/python");
    let mut p = PluginProcess::spawn(
        "echo",
        "env",
        &[&format!("PYTHONPATH={sdk}"), "python3", "-c", PLUGIN],
    )
    .unwrap();
    let d = serde_json::json!({});
    let desc = p.call("describe", d, Duration::from_secs(10)).unwrap();
    assert_eq!(desc["name"], "echo");
    let dev = Device {
        id: "porch".into(),
        name: "p".into(),
        driver: "plugin:echo".into(),
        address: "x".into(),
        capabilities: vec![Capability::Dimmer],
        tier: Tier::T4,
        timing: TimingProfile::default(),
        model: None,
        enabled: true,
        config: serde_json::Value::Null,
    };
    p.open(&dev).unwrap();
    p.apply(
        &dev,
        &OutputCommand::Cue {
            level: 40,
            preset: None,
            color: Rgb::WHITE,
        },
    )
    .unwrap();
    let ev = p.events.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(ev["params"]["type"], "sent");
    assert_eq!(ev["params"]["device_id"], "porch");
    assert!(p
        .call("pair", serde_json::json!({}), Duration::from_secs(5))
        .is_err());
}
