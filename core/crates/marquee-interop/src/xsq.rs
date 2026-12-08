//! `.xsq` sequence import/export (structure-level, clean-room).
//!
//! Mapping:
//! * xLights effect layers are per model; layer *k* of every model maps to
//!   Marquee layer `xl-k` (xLights layer 0 is the top, so Marquee orders
//!   them bottom-first).
//! * Raw xLights settings/palette strings are preserved in
//!   `params["xl_settings"]` / `params["xl_palette"]` so unchanged effects
//!   export byte-identically.
//! * Effects without an xLights equivalent are exported approximately and
//!   listed in the lossiness report.

use std::collections::BTreeMap;

use marquee_model::sequence::{BlendMode, Layer, Param};
use marquee_model::{EffectInstance, Palette, Rgb, Sequence, TimingMark, TimingTrack};

use crate::xml::{attr_u32, esc};
use crate::{InteropError, Lossiness, Result};

/// (marquee kind, xLights effect name)
const NAMES: &[(&str, &str)] = &[
    ("on", "On"),
    ("off", "Off"),
    ("color_wash", "Color Wash"),
    ("chase", "Single Strand"),
    ("twinkle", "Twinkle"),
    ("strobe", "Strobe"),
    ("bars", "Bars"),
    ("shimmer", "Shimmer"),
    ("wave", "Wave"),
    ("meteor", "Meteors"),
];

fn to_marquee(xl: &str) -> Option<&'static str> {
    NAMES.iter().find(|(_, x)| *x == xl).map(|(m, _)| *m)
}

fn to_xlights(m: &str) -> (&'static str, bool) {
    match NAMES.iter().find(|(k, _)| *k == m) {
        Some((_, x)) => (x, true),
        None => match m {
            "fade" | "pulse" => ("On", false),
            "rainbow" => ("Color Wash", false),
            _ => ("On", false),
        },
    }
}

fn parse_palette(s: &str) -> Palette {
    // `C_BUTTON_Palette1=#FF0000,C_CHECKBOX_Palette1=1,…` — only checked colours are active.
    let kv: BTreeMap<&str, &str> = s.split(',').filter_map(|p| p.split_once('=')).collect();
    let mut colors = Vec::new();
    for i in 1..=8 {
        let checked = kv
            .get(format!("C_CHECKBOX_Palette{i}").as_str())
            .map(|v| *v == "1")
            .unwrap_or(false);
        if let (true, Some(c)) = (checked, kv.get(format!("C_BUTTON_Palette{i}").as_str())) {
            if let Some(rgb) = Rgb::from_hex(c) {
                colors.push(rgb);
            }
        }
    }
    Palette { colors }
}

fn write_palette(p: &Palette) -> String {
    let mut parts = Vec::new();
    for i in 0..8 {
        let c = p.colors.get(i).copied().unwrap_or(Rgb::WHITE);
        parts.push(format!(
            "C_BUTTON_Palette{}={}",
            i + 1,
            c.to_hex().to_uppercase()
        ));
        parts.push(format!(
            "C_CHECKBOX_Palette{}={}",
            i + 1,
            (i < p.colors.len()) as u8
        ));
    }
    parts.join(",")
}

fn slug(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

pub fn import(s: &str) -> Result<(Sequence, Lossiness)> {
    let doc = roxmltree::Document::parse(s)?;
    let root = doc.root_element();
    if !root.has_tag_name("xsequence") {
        return Err(InteropError::Format("root is not <xsequence>".into()));
    }
    let mut report = Lossiness::default();
    let text = |tag: &str| {
        root.descendants()
            .find(|n| n.has_tag_name(tag))
            .and_then(|n| n.text())
            .map(|t| t.trim().to_string())
    };
    let duration_ms = text("sequenceDuration")
        .and_then(|v| v.parse::<f64>().ok())
        .map(|s| (s * 1000.0) as u32)
        .unwrap_or(0);
    let frame_ms = text("sequenceTiming")
        .and_then(|v| v.trim_end_matches("ms").trim().parse().ok())
        .unwrap_or(50);
    let mut seq = Sequence::new(
        &text("song").unwrap_or_else(|| "imported".into()),
        duration_ms.max(1),
        frame_ms,
    );
    seq.audio = text("mediaFile");

    let palettes: Vec<String> = root
        .descendants()
        .filter(|n| n.has_tag_name("ColorPalette"))
        .map(|n| n.text().unwrap_or("").to_string())
        .collect();
    let db: Vec<String> = root
        .descendants()
        .find(|n| n.has_tag_name("EffectDB"))
        .map(|d| {
            d.children()
                .filter(|n| n.has_tag_name("Effect"))
                .map(|n| n.text().unwrap_or("").to_string())
                .collect()
        })
        .unwrap_or_default();

    let mut layers: BTreeMap<usize, Vec<EffectInstance>> = BTreeMap::new();
    let mut next_id = 0u32;
    let Some(ee) = root.children().find(|n| n.has_tag_name("ElementEffects")) else {
        return Ok((seq, report));
    };
    for el in ee.children().filter(|n| n.has_tag_name("Element")) {
        let name = el.attribute("name").unwrap_or("");
        let ty = el.attribute("type").unwrap_or("model");
        let effect_layers: Vec<_> = el
            .children()
            .filter(|n| n.has_tag_name("EffectLayer"))
            .collect();
        if ty == "timing" {
            for l in effect_layers.iter().take(1) {
                let marks = l
                    .children()
                    .filter(|n| n.has_tag_name("Effect"))
                    .map(|e| TimingMark {
                        start_ms: attr_u32(e, &["startTime", "starttime"]).unwrap_or(0),
                        end_ms: attr_u32(e, &["endTime", "endtime"]),
                        label: e.attribute("label").unwrap_or("").into(),
                    })
                    .collect();
                let lname = name.to_lowercase();
                let kind = ["beats", "bars", "sections", "words", "phonemes"]
                    .iter()
                    .find(|k| lname.contains(&k[..k.len() - 1]))
                    .copied()
                    .unwrap_or("user");
                seq.timing_tracks.push(TimingTrack {
                    name: name.into(),
                    kind: kind.into(),
                    marks,
                });
            }
            continue;
        }
        if el
            .children()
            .any(|n| n.has_tag_name("SubModelEffectLayer") || n.has_tag_name("Strand"))
        {
            report.note(format!("'{name}': submodel/strand effects not imported"));
        }
        for (li, l) in effect_layers.iter().enumerate() {
            for e in l.children().filter(|n| n.has_tag_name("Effect")) {
                let xl_name = e.attribute("name").unwrap_or("Off");
                let kind = match to_marquee(xl_name) {
                    Some(k) => k.to_string(),
                    None => {
                        report.note(format!("effect '{xl_name}' has no Marquee equivalent yet (kept as xl:{xl_name}, renders blank)"));
                        format!("xl:{xl_name}")
                    }
                };
                let settings = e
                    .attribute("ref")
                    .and_then(|r| r.parse::<usize>().ok())
                    .and_then(|r| db.get(r))
                    .cloned()
                    .or_else(|| e.text().map(String::from))
                    .unwrap_or_default();
                let pal_raw = e
                    .attribute("palette")
                    .and_then(|r| r.parse::<usize>().ok())
                    .and_then(|r| palettes.get(r))
                    .cloned()
                    .unwrap_or_default();
                let mut params = BTreeMap::new();
                params.insert("xl_settings".into(), Param::Text(settings));
                params.insert("xl_palette".into(), Param::Text(pal_raw.clone()));
                if settings_has_curves(&params) {
                    report.note("value curves imported as raw settings only".to_string());
                }
                next_id += 1;
                layers.entry(li).or_default().push(EffectInstance {
                    id: format!("xl{next_id}"),
                    kind,
                    target: slug(name),
                    start_ms: attr_u32(e, &["startTime", "starttime"]).unwrap_or(0),
                    end_ms: attr_u32(e, &["endTime", "endtime"])
                        .unwrap_or(0)
                        .max(attr_u32(e, &["startTime"]).unwrap_or(0) + 1),
                    params,
                    palette: parse_palette(&pal_raw),
                    locked: true,
                    generated_by: None,
                    scene: None,
                });
            }
        }
    }
    // xLights layer 0 is the top → put it last.
    for (li, effects) in layers.into_iter().rev() {
        seq.layers.push(Layer {
            name: format!("xl-{li}"),
            blend: BlendMode::Normal,
            opacity: 1.0,
            effects,
            generated: false,
        });
    }
    Ok((seq, report))
}

fn settings_has_curves(p: &BTreeMap<String, Param>) -> bool {
    matches!(p.get("xl_settings"), Some(Param::Text(s)) if s.contains("VALUECURVE"))
}

/// Export to `.xsq`. `models` maps Marquee target ids to xLights model names
/// (identity if absent).
pub fn export(seq: &Sequence, models: &BTreeMap<String, String>) -> (String, Lossiness) {
    let mut report = Lossiness::default();
    let mut db: Vec<String> = Vec::new();
    let mut pals: Vec<String> = Vec::new();
    let intern = |v: &mut Vec<String>, s: String| -> usize {
        if let Some(i) = v.iter().position(|x| *x == s) {
            i
        } else {
            v.push(s);
            v.len() - 1
        }
    };
    // target → xLights layer index → effects
    let mut by_target: BTreeMap<String, BTreeMap<usize, Vec<String>>> = BTreeMap::new();
    let nl = seq.layers.len();
    for (i, layer) in seq.layers.iter().enumerate() {
        let xl_layer = nl - 1 - i;
        if layer.blend != BlendMode::Normal || layer.opacity < 1.0 {
            report.note(format!(
                "layer '{}': blend/opacity not exported",
                layer.name
            ));
        }
        for e in &layer.effects {
            let (name, exact) = match e.kind.strip_prefix("xl:") {
                Some(orig) => (orig.to_string(), true),
                None => {
                    let (n, exact) = to_xlights(&e.kind);
                    (n.to_string(), exact)
                }
            };
            if !exact {
                report.note(format!(
                    "effect '{}' exported approximately as '{name}'",
                    e.kind
                ));
            }
            let settings = match e.params.get("xl_settings") {
                Some(Param::Text(s)) => s.clone(),
                _ => {
                    if e.params.values().any(|p| matches!(p, Param::Curve(_))) {
                        report.note("value curves exported as their starting value".to_string());
                    }
                    format!("E_TEXTCTRL_Marquee_Kind={}", e.kind)
                }
            };
            let pal = match e.params.get("xl_palette") {
                Some(Param::Text(s)) if !s.is_empty() => s.clone(),
                _ => write_palette(&e.palette),
            };
            let r = intern(&mut db, settings);
            let p = intern(&mut pals, pal);
            let tgt = models
                .get(&e.target)
                .cloned()
                .unwrap_or_else(|| e.target.clone());
            by_target
                .entry(tgt)
                .or_default()
                .entry(xl_layer)
                .or_default()
                .push(format!(
                "<Effect ref=\"{r}\" name=\"{}\" startTime=\"{}\" endTime=\"{}\" palette=\"{p}\"/>",
                esc(&name),
                e.start_ms,
                e.end_ms
            ));
        }
    }

    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xsequence BaseChannel=\"0\" ChanCtrlBasic=\"0\" ChanCtrlColor=\"0\" FixedPointTiming=\"1\" ModelBlending=\"true\">\n");
    s += "  <head>\n    <version>2024.01</version>\n    <author>Marquee</author>\n";
    s += &format!("    <song>{}</song>\n", esc(&seq.name));
    s += &format!(
        "    <mediaFile>{}</mediaFile>\n",
        esc(seq.audio.as_deref().unwrap_or(""))
    );
    s += &format!("    <sequenceTiming>{} ms</sequenceTiming>\n", seq.frame_ms);
    s += &format!(
        "    <sequenceType>{}</sequenceType>\n",
        if seq.audio.is_some() {
            "Media"
        } else {
            "Animation"
        }
    );
    s += &format!(
        "    <sequenceDuration>{:.3}</sequenceDuration>\n  </head>\n",
        seq.duration_ms as f64 / 1000.0
    );
    s += "  <ColorPalettes>\n";
    for p in &pals {
        s += &format!("    <ColorPalette>{}</ColorPalette>\n", esc(p));
    }
    s += "  </ColorPalettes>\n  <EffectDB>\n";
    for d in &db {
        s += &format!("    <Effect>{}</Effect>\n", esc(d));
    }
    s += "  </EffectDB>\n  <DataLayers/>\n  <DisplayElements>\n";
    // Every element in ElementEffects must also be in DisplayElements or xLights drops it on save.
    for t in &seq.timing_tracks {
        s += &format!("    <Element collapsed=\"0\" type=\"timing\" name=\"{}\" visible=\"1\" active=\"1\"/>\n", esc(&t.name));
    }
    for tgt in by_target.keys() {
        s += &format!(
            "    <Element collapsed=\"0\" type=\"model\" name=\"{}\" visible=\"1\"/>\n",
            esc(tgt)
        );
    }
    s += "  </DisplayElements>\n  <ElementEffects>\n";
    for t in &seq.timing_tracks {
        s += &format!(
            "    <Element type=\"timing\" name=\"{}\">\n      <EffectLayer>\n",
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
                "        <Effect label=\"{}\" startTime=\"{}\" endTime=\"{}\"/>\n",
                esc(&m.label),
                m.start_ms,
                end
            );
        }
        s += "      </EffectLayer>\n    </Element>\n";
    }
    for (tgt, layers) in &by_target {
        s += &format!("    <Element type=\"model\" name=\"{}\">\n", esc(tgt));
        let max = layers.keys().max().copied().unwrap_or(0);
        for li in 0..=max {
            s += "      <EffectLayer>\n";
            for e in layers.get(&li).map(|v| v.as_slice()).unwrap_or(&[]) {
                s += &format!("        {e}\n");
            }
            s += "      </EffectLayer>\n";
        }
        s += "    </Element>\n";
    }
    s += &format!(
        "  </ElementEffects>\n  <nextid>{}</nextid>\n</xsequence>\n",
        db.len()
    );
    (s, report)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<xsequence BaseChannel="0">
  <head><song>Carol</song><mediaFile>carol.mp3</mediaFile><sequenceTiming>25 ms</sequenceTiming><sequenceDuration>10.000</sequenceDuration></head>
  <ColorPalettes><ColorPalette>C_BUTTON_Palette1=#FF0000,C_CHECKBOX_Palette1=1,C_BUTTON_Palette2=#00FF00,C_CHECKBOX_Palette2=0</ColorPalette></ColorPalettes>
  <EffectDB><Effect>E_SLIDER_Bars_BarCount=3</Effect><Effect>E_CHECKBOX_Fire=1</Effect></EffectDB>
  <DisplayElements><Element type="timing" name="Beats"/><Element type="model" name="Roof Line"/></DisplayElements>
  <ElementEffects>
    <Element type="timing" name="Beats"><EffectLayer><Effect label="" startTime="0" endTime="500"/><Effect label="" startTime="500" endTime="1000"/></EffectLayer></Element>
    <Element type="model" name="Roof Line">
      <EffectLayer><Effect ref="0" name="Bars" startTime="0" endTime="5000" palette="0"/></EffectLayer>
      <EffectLayer><Effect ref="1" name="Fire" startTime="1000" endTime="2000" palette="0"/></EffectLayer>
    </Element>
  </ElementEffects>
</xsequence>"##;

    #[test]
    fn import_basics() {
        let (s, rep) = import(SRC).unwrap();
        assert_eq!(s.frame_ms, 25);
        assert_eq!(s.duration_ms, 10_000);
        assert_eq!(s.audio.as_deref(), Some("carol.mp3"));
        assert_eq!(s.track("beats").unwrap().marks.len(), 2);
        assert_eq!(s.layers.len(), 2);
        assert_eq!(s.layers[1].name, "xl-0");
        let bars = &s.layers[1].effects[0];
        assert_eq!(bars.kind, "bars");
        assert_eq!(bars.target, "roof-line");
        assert_eq!(bars.palette.colors, vec![Rgb::new(255, 0, 0)]);
        assert!(rep.notes.iter().any(|n| n.contains("Fire")));
    }

    #[test]
    fn export_reimport_preserves_effects() {
        let (s, _) = import(SRC).unwrap();
        let mut names = BTreeMap::new();
        names.insert("roof-line".to_string(), "Roof Line".to_string());
        let (xml, _) = export(&s, &names);
        assert!(xml.contains("E_SLIDER_Bars_BarCount=3"));
        assert!(xml.contains("<Element collapsed=\"0\" type=\"model\" name=\"Roof Line\""));
        let (back, _) = import(&xml).unwrap();
        let a: Vec<_> = s
            .effects()
            .map(|e| (&e.kind, &e.target, e.start_ms, e.end_ms))
            .collect();
        let b: Vec<_> = back
            .effects()
            .map(|e| (&e.kind, &e.target, e.start_ms, e.end_ms))
            .collect();
        assert_eq!(a, b);
        assert_eq!(back.layers.len(), 2);
    }
}
