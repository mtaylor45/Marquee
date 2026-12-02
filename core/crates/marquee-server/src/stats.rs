//! Rendered-frame statistics: the "eyes" an LLM sequencer uses (MCP `get_frame_stats`).

use serde::Serialize;

use marquee_model::{Layout, Sequence};
use marquee_render::Renderer;

#[derive(Debug, Clone, Serialize)]
pub struct WindowStats {
    pub start_ms: u32,
    pub end_ms: u32,
    /// fixture → (mean brightness 0..1, coverage 0..1, colourfulness 0..1)
    pub fixtures: Vec<(String, f32, f32, f32)>,
}

pub fn frame_stats(
    layout: &Layout,
    seq: &Sequence,
    window_ms: u32,
    start_ms: u32,
    end_ms: u32,
) -> Vec<WindowStats> {
    let r = Renderer::new(layout, seq);
    let end = end_ms.min(seq.duration_ms);
    let window = window_ms.max(seq.frame_ms);
    let mut out = Vec::new();
    let mut w = start_ms;
    while w < end {
        let we = (w + window).min(end);
        let mut acc: Vec<(String, f32, f32, f32, u32)> = layout
            .fixtures
            .iter()
            .map(|f| (f.id.clone(), 0.0, 0.0, 0.0, 0))
            .collect();
        let mut t = w;
        while t < we {
            let frame = r.render(t);
            for a in acc.iter_mut() {
                let Some(px) = frame.get(&a.0) else { continue };
                let n = px.len().max(1) as f32;
                a.1 += px.iter().map(|c| c.luma()).sum::<f32>() / n;
                a.2 += px.iter().filter(|c| c.max_channel() > 12).count() as f32 / n;
                a.3 += px.iter().map(|c| c.to_hsv().s * c.to_hsv().v).sum::<f32>() / n;
                a.4 += 1;
            }
            t += seq.frame_ms;
        }
        out.push(WindowStats {
            start_ms: w,
            end_ms: we,
            fixtures: acc
                .into_iter()
                .map(|(id, b, c, s, k)| {
                    let k = k.max(1) as f32;
                    (id, b / k, c / k, s / k)
                })
                .collect(),
        });
        w = we;
    }
    out
}
