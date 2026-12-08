//! Marquee render core.
//!
//! `effects` → per-fixture buffers (`Renderer`) → per-device cells
//! (`DeviceMapper`) → per-tier programs (`degrade`) → `safety` policy.
//! A full render of a sequence for every device is a [`RenderedShow`].

pub mod degrade;
pub mod effects;
pub mod export;
pub mod mapper;
pub mod renderer;
pub mod safety;
pub mod scene;

pub use degrade::{compile_device, DegradeOptions, DeviceProgram, Keyframe, SceneCue};
pub use mapper::{ChannelMap, DeviceMapper};
pub use renderer::{FixtureFrame, Px, Renderer};
pub use safety::StrobePolicy;

use std::collections::BTreeMap;

use marquee_model::{Device, Layout, Rgb, Sequence};

/// Per-device cell series for a whole sequence: `frames[f][cell]`.
pub type DeviceSeries = Vec<Vec<Rgb>>;

/// Everything the output scheduler needs to play a sequence.
#[derive(Debug, Clone)]
pub struct RenderedShow {
    pub frame_ms: u32,
    pub frame_count: u32,
    pub series: BTreeMap<String, DeviceSeries>,
    pub programs: BTreeMap<String, DeviceProgram>,
}

/// Render a sequence for every enabled device and compile each into its tier's program.
pub fn render_show(
    layout: &Layout,
    devices: &[Device],
    seq: &Sequence,
    opts: &DegradeOptions,
) -> RenderedShow {
    let renderer = Renderer::new(layout, seq);
    let mapper = DeviceMapper::new(layout, devices);
    let n = seq.frame_count();
    let mut series: BTreeMap<String, DeviceSeries> = devices
        .iter()
        .map(|d| (d.id.clone(), Vec::with_capacity(n as usize)))
        .collect();
    for f in 0..n {
        let t = f * seq.frame_ms;
        let fx = renderer.render(t);
        let dev = mapper.map(&fx);
        for d in devices {
            let cells = dev
                .get(&d.id)
                .cloned()
                .unwrap_or_else(|| vec![Rgb::BLACK; d.cells() as usize]);
            series.get_mut(&d.id).unwrap().push(cells);
        }
    }
    let beats: Vec<u32> = seq
        .track("beats")
        .map(|t| t.marks.iter().map(|m| m.start_ms).collect())
        .unwrap_or_default();
    let sections: Vec<u32> = seq
        .track("sections")
        .map(|t| t.marks.iter().map(|m| m.start_ms).collect())
        .unwrap_or_default();
    let mut programs = BTreeMap::new();
    for d in devices {
        let s = &series[&d.id];
        let p = compile_device(d, s, seq.frame_ms, &beats, &sections, opts);
        programs.insert(d.id.clone(), p);
    }
    RenderedShow {
        frame_ms: seq.frame_ms,
        frame_count: n,
        series,
        programs,
    }
}
