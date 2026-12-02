//! FSEQ export of T0/T1 devices from a rendered show.

use marquee_fseq::{Fseq, VarHeader};
use marquee_model::Device;

use crate::mapper::ChannelMap;
use crate::RenderedShow;

/// Build an FSEQ covering every T0/T1 device using a packed channel map.
pub fn to_fseq(show: &RenderedShow, devices: &[Device], media: Option<&str>) -> (Fseq, ChannelMap) {
    let map = ChannelMap::build(devices);
    let step = show.frame_ms.clamp(1, 255) as u8;
    let mut f = Fseq::new(map.total, show.frame_count, step);
    for (id, start, count) in &map.entries {
        let Some(series) = show.series.get(id) else {
            continue;
        };
        for (fi, cells) in series.iter().enumerate() {
            let frame = f.frame_mut(fi as u32);
            for (ci, c) in cells.iter().enumerate() {
                let o = *start as usize + ci * 3;
                if o + 2 < (*start + *count) as usize + 1 && o + 2 < frame.len() {
                    frame[o] = c.r;
                    frame[o + 1] = c.g;
                    frame[o + 2] = c.b;
                }
            }
        }
    }
    if let Some(m) = media {
        f.headers.push(VarHeader::media(m));
    }
    f.headers.push(VarHeader::producer(concat!(
        "Marquee ",
        env!("CARGO_PKG_VERSION")
    )));
    (f, map)
}
