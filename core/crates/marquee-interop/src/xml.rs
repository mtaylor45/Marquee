/// Escape text for XML attributes/content.
pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&apos;"),
            c => o.push(c),
        }
    }
    o
}

pub fn attr_u32(n: roxmltree::Node, names: &[&str]) -> Option<u32> {
    names
        .iter()
        .find_map(|k| n.attribute(*k))
        .and_then(|v| v.trim().parse::<f64>().ok())
        .map(|v| v.max(0.0) as u32)
}

pub fn attr_f32(n: roxmltree::Node, name: &str) -> Option<f32> {
    n.attribute(name).and_then(|v| v.trim().parse().ok())
}
