//! `.xtiming` timing tracks.

use marquee_model::{TimingMark, TimingTrack};

use crate::xml::{attr_u32, esc};
use crate::Result;

pub fn parse(s: &str) -> Result<Vec<TimingTrack>> {
    let doc = roxmltree::Document::parse(s)?;
    let mut out = Vec::new();
    for t in doc.descendants().filter(|n| n.has_tag_name("timing")) {
        let name = t.attribute("name").unwrap_or("Timing").to_string();
        // One track per EffectLayer (multi-layer tracks: phrases/words/phonemes).
        let layers: Vec<_> = t
            .children()
            .filter(|n| n.has_tag_name("EffectLayer"))
            .collect();
        for (li, layer) in layers.iter().enumerate() {
            let marks = layer
                .children()
                .filter(|n| n.has_tag_name("Effect"))
                .map(|e| TimingMark {
                    start_ms: attr_u32(e, &["starttime", "startTime"]).unwrap_or(0),
                    end_ms: attr_u32(e, &["endtime", "endTime"]),
                    label: e.attribute("label").unwrap_or("").to_string(),
                })
                .collect();
            let kind = guess_kind(&name, li, layers.len());
            out.push(TimingTrack {
                name: if li == 0 {
                    name.clone()
                } else {
                    format!("{name} ({kind})")
                },
                kind,
                marks,
            });
        }
    }
    Ok(out)
}

fn guess_kind(name: &str, layer: usize, layers: usize) -> String {
    if layers == 3 {
        return ["phrases", "words", "phonemes"][layer].into();
    }
    let n = name.to_lowercase();
    for k in ["beats", "bars", "sections", "words", "phonemes", "onsets"] {
        if n.contains(&k[..k.len() - 1]) {
            return k.into();
        }
    }
    "user".into()
}

pub fn write(tracks: &[TimingTrack]) -> String {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<timings>\n");
    for t in tracks {
        s += &format!(
            "  <timing name=\"{}\" SourceVersion=\"marquee\">\n    <EffectLayer>\n",
            esc(&t.name)
        );
        for (i, m) in t.marks.iter().enumerate() {
            let end = m.end_ms.unwrap_or_else(|| {
                t.marks
                    .get(i + 1)
                    .map(|n| n.start_ms)
                    .unwrap_or(m.start_ms + 1)
            });
            s += &format!(
                "      <Effect label=\"{}\" starttime=\"{}\" endtime=\"{}\" />\n",
                esc(&m.label),
                m.start_ms,
                end
            );
        }
        s += "    </EffectLayer>\n  </timing>\n";
    }
    s + "</timings>\n"
}

#[cfg(test)]
mod tests {
    #[test]
    fn roundtrip() {
        let src = r#"<?xml version="1.0"?><timings><timing name="Beats" SourceVersion="2024.1"><EffectLayer>
            <Effect label="1" starttime="0" endtime="500"/><Effect label="2" starttime="500" endtime="1000"/>
            </EffectLayer></timing></timings>"#;
        let t = super::parse(src).unwrap();
        assert_eq!(t[0].kind, "beats");
        assert_eq!(t[0].marks[1].start_ms, 500);
        let back = super::parse(&super::write(&t)).unwrap();
        assert_eq!(back, t);
    }
}
