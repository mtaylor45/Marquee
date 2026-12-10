//! Demo project: the example front-yard plan (Govee roofline, sconces,
//! spotlights and path lights; two Caséta plugs; LiteTunes light, outlets
//! and speaker) plus a 32 s sequence. Devices come from the catalog via the
//! plan file, exactly as the Add device wizard would create them.

use marquee_model::sequence::{BlendMode, Layer, Param};
use marquee_model::{EffectInstance, Palette, Rgb, Sequence, TimingMark, TimingTrack};

use crate::project::Project;
use crate::setup::{apply, Plan};

pub const PLAN: &str = include_str!("../../../../examples/plans/front-yard.json");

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
        scene: None,
    }
}

/// 32 s at 120 BPM: intro wash, verse chase, chorus pulses (plugs and
/// outlets switch on), outro fade.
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
                "house",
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
            fx(
                "p1",
                "wave",
                "path",
                0,
                24_000,
                &[green, gold],
                &[("speed", Param::Num(0.3))],
            ),
            fx("s1", "on", "strings", 16_000, 24_000, &[white], &[]),
            fx("o1", "on", "outlets", 16_000, 24_000, &[white], &[]),
            fx(
                "l1",
                "on",
                "litetunes",
                8000,
                24_000,
                &[white],
                &[("brightness", Param::Num(0.7))],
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
            "roof",
            0,
            16_000,
            &[white, gold],
            &[("density", Param::Num(0.3))],
        )],
    });
    s
}

pub fn write(p: &Project) -> anyhow::Result<()> {
    let plan: Plan = serde_json::from_str(PLAN)?;
    apply(p, &plan)?;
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
        player: None,
    }])?;
    Ok(())
}
