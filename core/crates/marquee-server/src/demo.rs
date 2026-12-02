//! Demo project mirroring the phase-1 "my yard" rig: Govee roofline
//! (razer, 15 segments), a Hue Entertainment area (2 Play bars, gradient
//! strip, 2 bulbs), two LIFX sconces, a WLED/DDP pixel string, a Caséta
//! porch dimmer (T4) and LiteTunes (T4 presets). Addresses are placeholders.

use serde_json::json;

use marquee_drivers::discovery::default_profile;
use marquee_model::layout::{BufferStyle, NodeMap};
use marquee_model::sequence::{BlendMode, Layer, Param};
use marquee_model::{
    Capability, Device, EffectInstance, Fixture, Group, Layout, Palette, Point3, Rgb, Sequence,
    TimingMark, TimingTrack,
};

use crate::project::Project;

fn dev(
    id: &str,
    name: &str,
    driver: &str,
    mode: Option<&str>,
    addr: &str,
    caps: Vec<Capability>,
    config: serde_json::Value,
) -> Device {
    let (tier, timing) = default_profile(driver, mode);
    Device {
        id: id.into(),
        name: name.into(),
        driver: driver.into(),
        address: addr.into(),
        capabilities: caps,
        tier,
        timing,
        model: None,
        enabled: true,
        config,
    }
}

pub fn devices() -> Vec<Device> {
    vec![
        dev(
            "roofline",
            "Govee Permanent Lights Pro",
            "govee",
            Some("razer"),
            "192.168.40.21",
            vec![
                Capability::Onoff,
                Capability::Rgb,
                Capability::Segments { n: 15 },
            ],
            json!({"mode": "razer"}),
        ),
        dev(
            "hue-tv",
            "Hue TV area",
            "hue-entertainment",
            None,
            "192.168.40.2",
            vec![Capability::Rgb, Capability::Segments { n: 7 }],
            json!({"bridge": "192.168.40.2", "application_id": "", "clientkey": "", "config_id": "00000000-0000-0000-0000-000000000000"}),
        ),
        dev(
            "sconce-l",
            "LIFX sconce left",
            "lifx",
            None,
            "192.168.40.31",
            vec![Capability::Onoff, Capability::Rgb],
            json!({"mac": "d0:73:d5:00:00:01"}),
        ),
        dev(
            "sconce-r",
            "LIFX sconce right",
            "lifx",
            None,
            "192.168.40.32",
            vec![Capability::Onoff, Capability::Rgb],
            json!({"mac": "d0:73:d5:00:00:02"}),
        ),
        dev(
            "tree-px",
            "WLED mini tree",
            "ddp",
            None,
            "192.168.40.50",
            vec![Capability::Pixels {
                n: 100,
                order: "GRB".into(),
            }],
            json!({}),
        ),
        dev(
            "porch",
            "Caséta porch dimmer",
            "plugin:leap",
            None,
            "leap:zone/3",
            vec![Capability::Onoff, Capability::Dimmer],
            json!({}),
        ),
        dev(
            "litetunes",
            "LiteTunes projector",
            "plugin:lumitunes",
            None,
            "http://lumitunes:8080",
            vec![
                Capability::Presets { n: 10 },
                Capability::Relay { n: 6 },
                Capability::AudioSink {
                    protocol: "dlna".into(),
                },
            ],
            json!({}),
        ),
    ]
}

pub fn layout() -> Layout {
    let p = |x: f32, y: f32| Point3 { x, y, z: 0.0 };
    let mut roof = Fixture::line(
        "roof",
        "Roofline",
        60,
        p(0.0, 6.0),
        p(14.0, 6.0),
        "roofline",
    );
    roof.map = vec![NodeMap {
        device: "roofline".into(),
        node_start: 0,
        cell_start: 0,
        count: 60,
        reverse: false,
    }];
    let mut tree = Fixture::line(
        "tree",
        "Mini tree",
        100,
        p(4.0, 0.0),
        p(5.0, 2.0),
        "tree-px",
    );
    tree.kind = marquee_model::FixtureType::Tree;
    let mut tv = Fixture::line("tv", "TV area", 7, p(8.0, 1.0), p(10.0, 1.0), "hue-tv");
    tv.kind = marquee_model::FixtureType::Custom;
    Layout {
        fixtures: vec![
            roof,
            tree,
            tv,
            Fixture::single("sconce-l", "Sconce L", p(6.0, 2.0), "sconce-l"),
            Fixture::single("sconce-r", "Sconce R", p(11.0, 2.0), "sconce-r"),
            Fixture::single("porch", "Porch", p(9.0, 2.5), "porch"),
            Fixture::single("litetunes", "LiteTunes", p(2.0, 0.0), "litetunes"),
        ],
        groups: vec![
            Group {
                id: "house".into(),
                name: "House sweep".into(),
                members: vec![
                    "roof".into(),
                    "tree".into(),
                    "tv".into(),
                    "sconce-l".into(),
                    "sconce-r".into(),
                ],
                buffer_style: BufferStyle::AsOneCanvas,
            },
            Group {
                id: "all".into(),
                name: "Everything".into(),
                members: vec!["house".into(), "porch".into(), "litetunes".into()],
                buffer_style: BufferStyle::PerModel,
            },
        ],
        background: None,
    }
}

fn fx(
    id: &str,
    kind: &str,
    target: &str,
    s: u32,
    e: u32,
    colors: &[Rgb],
    params: &[(&str, Param)],
) -> EffectInstance {
    EffectInstance {
        id: id.into(),
        kind: kind.into(),
        target: target.into(),
        start_ms: s,
        end_ms: e,
        params: params
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect(),
        palette: Palette {
            colors: colors.to_vec(),
        },
        locked: false,
        generated_by: Some("demo".into()),
    }
}

/// 32 s demo at 120 BPM: intro wash, verse chase, chorus pulses, outro fade.
pub fn sequence() -> Sequence {
    let red = Rgb::new(255, 20, 20);
    let green = Rgb::new(20, 255, 60);
    let gold = Rgb::new(255, 170, 40);
    let white = Rgb::new(255, 240, 220);
    let mut s = Sequence::new("Demo", 32_000, 25);
    s.timing_tracks.push(TimingTrack {
        name: "Beats".into(),
        kind: "beats".into(),
        marks: (0..64)
            .map(|i| TimingMark {
                start_ms: i * 500,
                end_ms: None,
                label: String::new(),
            })
            .collect(),
    });
    s.timing_tracks.push(TimingTrack {
        name: "Sections".into(),
        kind: "sections".into(),
        marks: [
            (0, "intro"),
            (8000, "verse"),
            (16_000, "chorus"),
            (24_000, "outro"),
        ]
        .iter()
        .map(|(t, l)| TimingMark {
            start_ms: *t,
            end_ms: None,
            label: l.to_string(),
        })
        .collect(),
    });
    s.layers.push(Layer {
        name: "Base".into(),
        blend: BlendMode::Normal,
        opacity: 1.0,
        generated: false,
        effects: vec![
            fx("b1", "color_wash", "house", 0, 8000, &[red, green], &[]),
            fx(
                "b2",
                "chase",
                "house",
                8000,
                16_000,
                &[red, green, gold],
                &[("cycles", Param::Num(8.0)), ("width", Param::Num(0.25))],
            ),
            fx(
                "b3",
                "pulse",
                "all",
                16_000,
                24_000,
                &[red, green, gold, white],
                &[("decay", Param::Num(5.0))],
            ),
            fx(
                "b4",
                "fade",
                "all",
                24_000,
                32_000,
                &[gold],
                &[("from", Param::Num(1.0)), ("to", Param::Num(0.0))],
            ),
        ],
    });
    s.layers.push(Layer {
        name: "Sparkle".into(),
        blend: BlendMode::Add,
        opacity: 0.8,
        generated: false,
        effects: vec![fx(
            "t1",
            "twinkle",
            "tree",
            0,
            32_000,
            &[white, gold],
            &[("density", Param::Num(0.4))],
        )],
    });
    s
}

pub fn write(p: &Project) -> anyhow::Result<()> {
    p.save_devices(&devices())?;
    p.save_layout(&layout())?;
    p.save_sequence("demo", &sequence())?;
    p.save_playlists(&[marquee_model::Playlist {
        id: "nightly".into(),
        name: "Nightly".into(),
        items: vec![marquee_model::schedule::PlaylistItem::Sequence {
            name: "demo".into(),
        }],
        repeat: true,
        shuffle: false,
    }])?;
    p.save_schedules(&[marquee_model::Schedule {
        id: "holiday".into(),
        playlist: "nightly".into(),
        rrule: "FREQ=DAILY;BYMONTH=11,12,1".into(),
        start: marquee_model::schedule::TimeAnchor::Sunset { offset_min: 15 },
        end: marquee_model::schedule::TimeAnchor::Clock {
            hhmm: "22:00".into(),
        },
        priority: 0,
        curfew: Some("22:30".into()),
        enabled: false,
    }])?;
    Ok(())
}
