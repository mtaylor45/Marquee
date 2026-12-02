//! Drivers against local protocol simulators.

use std::time::Duration;

use base64::Engine;
use marquee_drivers::{discovery, proto, sim, Driver};
use marquee_model::{Capability, Device, Rgb, Tier, TimingProfile};
use marquee_sched::OutputCommand;

fn dev(driver: &str, addr: String, caps: Vec<Capability>, config: serde_json::Value) -> Device {
    Device {
        id: format!("{driver}-1"),
        name: "t".into(),
        driver: driver.into(),
        address: addr,
        capabilities: caps,
        tier: Tier::T1,
        timing: TimingProfile::default(),
        model: None,
        enabled: true,
        config,
    }
}

#[test]
fn govee_discovery_and_razer_stream() {
    let light = sim::govee_light("127.0.0.1:0", "H705A", "AA:BB:CC:DD:EE:FF", 47402).unwrap();
    let found = discovery::govee(Duration::from_millis(400), Some(light.addr), 47402).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].model, "H705A");

    let mut d = dev(
        "govee",
        light.addr.to_string(),
        vec![Capability::Segments { n: 3 }],
        serde_json::json!({"mode": "razer"}),
    );
    d.address = light.addr.to_string();
    let mut g = marquee_drivers::govee::GoveeDriver::new().unwrap();
    g.apply(
        &d,
        &OutputCommand::Frame {
            cells: vec![
                Rgb::new(255, 0, 0),
                Rgb::new(0, 255, 0),
                Rgb::new(0, 0, 255),
            ],
        },
    )
    .unwrap();
    let pkts = light.wait_for(4, Duration::from_secs(2));
    // scan, turn, razer enable, razer frame
    let last: serde_json::Value = serde_json::from_slice(pkts.last().unwrap()).unwrap();
    assert_eq!(last["msg"]["cmd"], "razer");
    let raw = base64::engine::general_purpose::STANDARD
        .decode(last["msg"]["data"]["pt"].as_str().unwrap())
        .unwrap();
    assert_eq!(&raw[3..9], &[0xB0, 0x00, 0x03, 255, 0, 0]);
}

#[test]
fn lifx_discovery_and_multizone() {
    let bulb = sim::lifx_bulb("127.0.0.1:0", [0xd0, 0x73, 0xd5, 1, 2, 3]).unwrap();
    let found = discovery::lifx(Duration::from_millis(300), Some(bulb.addr)).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, "d0:73:d5:01:02:03");

    let d = dev(
        "lifx",
        bulb.addr.to_string(),
        vec![Capability::Segments { n: 16 }],
        serde_json::json!({"mac": "d0:73:d5:01:02:03"}),
    );
    let mut l = marquee_drivers::lifx::LifxDriver::new().unwrap();
    l.apply(
        &d,
        &OutputCommand::Keyframe {
            cells: vec![Rgb::WHITE; 16],
            transition_ms: 500,
        },
    )
    .unwrap();
    let pkts = bulb.wait_for(2, Duration::from_secs(2));
    let (ty, target) = proto::lifx::parse_header(pkts.last().unwrap()).unwrap();
    assert_eq!(ty, proto::lifx::SET_EXTENDED_COLOR_ZONES);
    assert_eq!(target & 0xffff_ffff_ffff, 0x0302_01d5_73d0);
}

#[test]
fn ddp_and_wled_reach_the_wire() {
    let cap = sim::UdpCapture::bind("127.0.0.1:0").unwrap();
    let d = dev(
        "ddp",
        cap.addr.to_string(),
        vec![Capability::Pixels {
            n: 600,
            order: "GRB".into(),
        }],
        serde_json::Value::Null,
    );
    let mut ddp = marquee_drivers::stream::DdpDriver::new().unwrap();
    ddp.apply(
        &d,
        &OutputCommand::Frame {
            cells: vec![Rgb::new(1, 2, 3); 600],
        },
    )
    .unwrap();
    let p = cap.wait_for(2, Duration::from_secs(2));
    assert_eq!(p.len(), 2);
    assert_eq!(&p[0][10..13], &[2, 1, 3], "GRB order applied");
    assert_eq!(p[1][0] & 0x01, 1);
}
