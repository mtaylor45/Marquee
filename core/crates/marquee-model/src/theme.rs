//! Scene and theme library: curated palettes and scenes as data.
//!
//! A **palette** is an ordered list of named colours. A **scene** is a
//! reusable composition: a palette plus brightness, relative motion, effect
//! preferences ("looks") and optional per-role palettes. A **theme
//! collection** groups related scenes.
//!
//! Collections are JSON under `/catalog/themes`, compiled in like the device
//! catalog and extended or overridden per project
//! (`$MARQUEE_CATALOG/themes/`, `<project>/catalog/themes/`). Nothing here
//! renders anything: applying a scene materialises ordinary
//! [`EffectInstance`](crate::EffectInstance)s (see `marquee_render::scene`),
//! so a saved sequence never needs the catalog to play.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::sequence::Param;
use crate::{ModelError, Result, Rgb};

/// Current theme file schema.
pub const THEME_SCHEMA: u32 = 1;

/// Abstract lighting roles a project can map fixtures or groups to
/// (`layout.json` → `roles`). Ecosystem-agnostic: never product models.
pub const ROLES: &[&str] = &[
    "roofline",
    "architectural_uplighting",
    "pathway",
    "entrance_lantern",
    "seasonal_decoration",
];

/// Roles that stay restrained and practical whatever the scene's motion.
pub const RESTRAINED_ROLES: &[&str] = &["pathway", "entrance_lantern"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NamedColor {
    pub name: String,
    pub hex: String,
}

impl NamedColor {
    pub fn rgb(&self) -> Option<Rgb> {
        valid_hex(&self.hex)
            .then(|| Rgb::from_hex(&self.hex))
            .flatten()
    }
}

/// `#rrggbb`, exactly six hex digits.
pub fn valid_hex(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Category {
    pub id: String,
    pub name: String,
}

/// One effect preference: an existing Marquee effect type plus parameters.
/// `colors` (colour ids) narrows the palette, e.g. golden-only twinkles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LookSpec {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub params: BTreeMap<String, Param>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub colors: Vec<String>,
}

/// Effect preferences: `calm` for gentle sections, `lift` for energetic
/// ones, optional `sparkle` accent on pixel lights.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneLooks {
    pub calm: LookSpec,
    pub lift: LookSpec,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sparkle: Option<LookSpec>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub id: String,
    pub name: String,
    pub category: String,
    #[serde(default)]
    pub mood: Vec<String>,
    pub description: String,
    /// Human-readable effect suggestions (shown in the picker).
    #[serde(default)]
    pub choreography: String,
    /// Ordered colour ids into the collection's `colors`.
    pub palette: Vec<String>,
    /// Colour ids shown as dark gaps, never used as a single-colour fill.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unlit: Vec<String>,
    /// Relative motion intensity 0..=1. A creative preference, not a rate.
    pub motion: f32,
    /// `default` plus optional per-role levels, each 0..=1.
    pub brightness: BTreeMap<String, f32>,
    /// Optional per-role palettes (colour ids), used only when the project
    /// maps that role.
    #[serde(default)]
    pub roles: BTreeMap<String, Vec<String>>,
    pub looks: SceneLooks,
    #[serde(default)]
    pub applications: Vec<String>,
    #[serde(default)]
    pub notes: Vec<String>,
}

/// Optional "this song suits that scene" hint. Titles only: no durations,
/// paths or provider ids.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SongHint {
    pub title: String,
    pub scene: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeCollection {
    pub schema: u32,
    pub id: String,
    pub name: String,
    #[serde(default = "one")]
    pub version: u32,
    pub description: String,
    #[serde(default)]
    pub categories: Vec<Category>,
    pub colors: BTreeMap<String, NamedColor>,
    pub scenes: Vec<Scene>,
    #[serde(default)]
    pub songs: Vec<SongHint>,
    /// `builtin`, `project` or `user`; set by the loader, not the file.
    #[serde(default)]
    pub source: String,
}

fn one() -> u32 {
    1
}

/// Provenance stamped on effects a scene produced. Informational only:
/// rendering never looks it up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneRef {
    pub theme: String,
    pub scene: String,
    pub name: String,
    pub version: u32,
}

impl SceneRef {
    /// `theme:scene`, the namespaced id used by the API and MCP.
    pub fn key(&self) -> String {
        format!("{}:{}", self.theme, self.scene)
    }
}

fn is_slug(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

impl ThemeCollection {
    pub fn scene(&self, id: &str) -> Option<&Scene> {
        self.scenes.iter().find(|s| s.id == id)
    }

    pub fn color(&self, id: &str) -> Option<Rgb> {
        self.colors.get(id).and_then(|c| c.rgb())
    }

    fn colors_of(&self, ids: &[String]) -> Vec<Rgb> {
        ids.iter().filter_map(|i| self.color(i)).collect()
    }

    /// The scene's primary palette, in its defined order.
    pub fn palette(&self, scene: &Scene) -> Vec<Rgb> {
        self.colors_of(&scene.palette)
    }

    /// Palette for single-colour fills: the primary palette without `unlit`.
    pub fn solid_palette(&self, scene: &Scene) -> Vec<Rgb> {
        let ids: Vec<String> = scene
            .palette
            .iter()
            .filter(|c| !scene.unlit.contains(c))
            .cloned()
            .collect();
        let p = self.colors_of(&ids);
        if p.is_empty() {
            self.palette(scene)
        } else {
            p
        }
    }

    /// Palette for a role, falling back to the primary palette.
    pub fn role_palette(&self, scene: &Scene, role: Option<&str>) -> Vec<Rgb> {
        role.and_then(|r| scene.roles.get(r))
            .map(|ids| self.colors_of(ids))
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| self.palette(scene))
    }

    pub fn colors_for(&self, ids: &[String]) -> Vec<Rgb> {
        self.colors_of(ids)
    }

    pub fn scene_ref(&self, scene: &Scene) -> SceneRef {
        SceneRef {
            theme: self.id.clone(),
            scene: scene.id.clone(),
            name: scene.name.clone(),
            version: self.version,
        }
    }

    /// Structural problems (empty when valid). Effect types and parameter
    /// ranges are checked by `marquee_render::scene::check`, which knows
    /// the effect library.
    pub fn check(&self) -> Vec<String> {
        let mut p = vec![];
        let id = &self.id;
        if self.schema != THEME_SCHEMA {
            p.push(format!("{id}: unsupported schema {}", self.schema));
        }
        if !is_slug(id) {
            p.push(format!(
                "theme id {id:?} must be lowercase letters, digits and -"
            ));
        }
        if self.name.trim().is_empty() {
            p.push(format!("{id}: missing name"));
        }
        if self.description.trim().is_empty() {
            p.push(format!("{id}: missing description"));
        }
        for (cid, c) in &self.colors {
            if !valid_hex(&c.hex) {
                p.push(format!("{id}: colour {cid} has invalid hex {:?}", c.hex));
            }
            if c.name.trim().is_empty() {
                p.push(format!("{id}: colour {cid} has no name"));
            }
        }
        let cats: BTreeSet<&str> = self.categories.iter().map(|c| c.id.as_str()).collect();
        if cats.len() != self.categories.len() {
            p.push(format!("{id}: duplicate category id"));
        }
        if self.scenes.is_empty() {
            p.push(format!("{id}: no scenes"));
        }
        let mut seen = BTreeSet::new();
        for s in &self.scenes {
            let sid = format!("{id}:{}", s.id);
            if !seen.insert(s.id.as_str()) {
                p.push(format!("duplicate scene id {sid}"));
            }
            if !is_slug(&s.id) {
                p.push(format!(
                    "scene id {sid} must be lowercase letters, digits and -"
                ));
            }
            if s.name.trim().is_empty() {
                p.push(format!("{sid}: missing name"));
            }
            if s.description.trim().is_empty() {
                p.push(format!("{sid}: missing description"));
            }
            if !cats.is_empty() && !cats.contains(s.category.as_str()) {
                p.push(format!("{sid}: unknown category {}", s.category));
            }
            if s.palette.is_empty() {
                p.push(format!("{sid}: empty palette"));
            }
            let mut refs: Vec<(&str, &String)> = s.palette.iter().map(|c| ("palette", c)).collect();
            refs.extend(s.unlit.iter().map(|c| ("unlit", c)));
            for (role, ids) in &s.roles {
                if !ROLES.contains(&role.as_str()) {
                    p.push(format!("{sid}: unknown role {role}"));
                }
                if ids.is_empty() {
                    p.push(format!("{sid}: role {role} has an empty palette"));
                }
                refs.extend(ids.iter().map(|c| ("role", c)));
            }
            for l in [
                Some(&s.looks.calm),
                Some(&s.looks.lift),
                s.looks.sparkle.as_ref(),
            ]
            .into_iter()
            .flatten()
            {
                refs.extend(l.colors.iter().map(|c| ("look", c)));
            }
            for (what, c) in refs {
                if !self.colors.contains_key(c) {
                    p.push(format!("{sid}: {what} uses unknown colour {c}"));
                }
            }
            for u in &s.unlit {
                if !s.palette.contains(u) {
                    p.push(format!("{sid}: unlit colour {u} is not in the palette"));
                }
            }
            if !(0.0..=1.0).contains(&s.motion) || !s.motion.is_finite() {
                p.push(format!("{sid}: motion {} not in 0..=1", s.motion));
            }
            if !s.brightness.contains_key("default") {
                p.push(format!("{sid}: brightness needs a default"));
            }
            for (k, v) in &s.brightness {
                if k != "default" && !ROLES.contains(&k.as_str()) {
                    p.push(format!("{sid}: brightness for unknown role {k}"));
                }
                if !(0.0..=1.0).contains(v) || !v.is_finite() {
                    p.push(format!("{sid}: brightness {k} = {v} not in 0..=1"));
                }
            }
        }
        for h in &self.songs {
            if h.title.trim().is_empty() {
                p.push(format!("{id}: song hint with no title"));
            }
            if self.scene(&h.scene).is_none() {
                p.push(format!(
                    "{id}: song {:?} suggests unknown scene {}",
                    h.title, h.scene
                ));
            }
        }
        p
    }
}

impl Scene {
    /// Brightness for a role (or the scene default).
    pub fn level(&self, role: Option<&str>) -> f32 {
        role.and_then(|r| self.brightness.get(r))
            .or_else(|| self.brightness.get("default"))
            .copied()
            .unwrap_or(0.8)
            .clamp(0.0, 1.0)
    }
}

const BUNDLED: &[&str] = &[include_str!(
    "../../../../catalog/themes/christmas-at-hogwarts.json"
)];

/// All theme collections the project can use.
#[derive(Debug, Clone, Default)]
pub struct ThemeLibrary {
    pub themes: Vec<ThemeCollection>,
    /// Files that failed to load or validate (skipped, not fatal).
    pub problems: Vec<String>,
}

impl ThemeLibrary {
    pub fn bundled() -> Self {
        let mut lib = ThemeLibrary::default();
        for t in BUNDLED {
            let mut c: ThemeCollection = serde_json::from_str(t).expect("bundled theme file");
            c.source = "builtin".into();
            lib.themes.push(c);
        }
        lib
    }

    /// Parse one collection file (no validation beyond JSON shape).
    pub fn parse(text: &str) -> Result<ThemeCollection> {
        Ok(serde_json::from_str(text)?)
    }

    /// Add `dir/themes/*.json` (same theme id replaces). A file that fails
    /// to parse or validate with `check` is skipped and reported.
    pub fn overlay_dir(
        &mut self,
        dir: &Path,
        source: &str,
        check: impl Fn(&ThemeCollection) -> Vec<String>,
    ) {
        let d = dir.join("themes");
        let Ok(rd) = std::fs::read_dir(&d) else {
            return;
        };
        let mut files: Vec<_> = rd
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .collect();
        files.sort();
        for f in files {
            let name = f.display().to_string();
            let parsed = std::fs::read_to_string(&f)
                .map_err(|e| e.to_string())
                .and_then(|t| Self::parse(&t).map_err(|e| e.to_string()));
            match parsed {
                Err(e) => self.problems.push(format!("{name}: {e}")),
                Ok(mut c) => {
                    let bad = check(&c);
                    if !bad.is_empty() {
                        self.problems.push(format!("{name}: {}", bad.join("; ")));
                        continue;
                    }
                    c.source = source.into();
                    self.themes.retain(|t| t.id != c.id);
                    self.themes.push(c);
                }
            }
        }
    }

    pub fn theme(&self, id: &str) -> Option<&ThemeCollection> {
        self.themes.iter().find(|t| t.id == id)
    }

    /// Look up `theme:scene`.
    pub fn resolve(&self, key: &str) -> Result<(&ThemeCollection, &Scene)> {
        let (t, s) = key.split_once(':').ok_or_else(|| ModelError::Invalid {
            what: "scene",
            why: format!("{key:?} is not theme:scene"),
        })?;
        let theme = self.theme(t).ok_or_else(|| ModelError::Invalid {
            what: "scene",
            why: format!("unknown theme {t}"),
        })?;
        let scene = theme.scene(s).ok_or_else(|| ModelError::Invalid {
            what: "scene",
            why: format!("unknown scene {key}"),
        })?;
        Ok((theme, scene))
    }

    /// Scenes suggested for a song title (exact normalised match first,
    /// then the hint appearing as whole words inside the title, longest
    /// hint first). Suggestions only: never applied automatically.
    pub fn recommend(&self, song_title: &str) -> Vec<(&ThemeCollection, &Scene, &SongHint)> {
        let t = normalize_title(song_title);
        if t.is_empty() {
            return vec![];
        }
        let padded = format!(" {t} ");
        let mut hits: Vec<(usize, bool, &ThemeCollection, &Scene, &SongHint)> = vec![];
        for th in &self.themes {
            for h in &th.songs {
                let n = normalize_title(&h.title);
                if n.is_empty() {
                    continue;
                }
                let exact = n == t;
                if exact || padded.contains(&format!(" {n} ")) {
                    if let Some(s) = th.scene(&h.scene) {
                        hits.push((n.len(), exact, th, s, h));
                    }
                }
            }
        }
        hits.sort_by(|a, b| b.1.cmp(&a.1).then(b.0.cmp(&a.0)));
        hits.into_iter().map(|(_, _, t, s, h)| (t, s, h)).collect()
    }
}

/// Lowercase words: drops a file extension, a leading track number,
/// apostrophes and other punctuation, and a leading "the".
pub fn normalize_title(s: &str) -> String {
    let s = s.rsplit('/').next().unwrap_or(s);
    let s = match s.rsplit_once('.') {
        Some((a, ext))
            if (2..=4).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()) =>
        {
            a
        }
        _ => s,
    };
    let lower = s.to_lowercase().replace(['\'', '’'], "");
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let mut w: &[&str] = &words;
    if w.len() > 1 && w[0].chars().all(|c| c.is_ascii_digit()) {
        w = &w[1..];
    }
    if w.len() > 1 && w[0] == "the" {
        w = &w[1..];
    }
    w.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lib() -> ThemeLibrary {
        ThemeLibrary::bundled()
    }

    #[test]
    fn bundled_collection_is_valid() {
        let l = lib();
        for t in &l.themes {
            assert!(t.check().is_empty(), "{:?}", t.check());
        }
    }

    /// The exact palettes from the Christmas at Hogwarts specification.
    #[test]
    fn christmas_at_hogwarts_matches_spec() {
        let l = lib();
        let t = l.theme("christmas-at-hogwarts").expect("bundled");
        assert_eq!(t.name, "Christmas at Hogwarts");
        let spec: &[(&str, &str, &str, &[&str])] = &[
            (
                "great-hall",
                "Christmas in the Great Hall",
                "scenes",
                &["#821821", "#16543A", "#D4AF37", "#FFC879", "#FFF0CF"],
            ),
            (
                "hedwigs-flight",
                "Hedwig's Flight",
                "scenes",
                &["#121C50", "#4245A8", "#8D64CF", "#A9D8F5", "#F1F5FF"],
            ),
            (
                "winter-at-hogwarts",
                "Winter at Hogwarts",
                "scenes",
                &["#173F68", "#498AB9", "#9AD6ED", "#CCDCEB", "#F4FAFF"],
            ),
            (
                "gryffindor-christmas",
                "Gryffindor Christmas",
                "scenes",
                &["#650F20", "#A32638", "#C38A28", "#ECA44A", "#FFD6A0"],
            ),
            (
                "yule-ball",
                "The Yule Ball",
                "scenes",
                &["#25265C", "#53478F", "#9E88C8", "#B9D4E8", "#F6F0FF"],
            ),
            (
                "forbidden-forest",
                "The Forbidden Forest",
                "scenes",
                &["#10382C", "#1D684F", "#438772", "#497888", "#CFB56A"],
            ),
            (
                "spellbound",
                "Spellbound",
                "scenes",
                &["#5727A3", "#9852D4", "#30B9C4", "#F2C052", "#F8F5FF"],
            ),
            (
                "christmas-eve-candlelight",
                "Christmas Eve by Candlelight",
                "scenes",
                &["#66251B", "#AC5425", "#E49A40", "#FFC777", "#FFE8BF"],
            ),
            (
                "house-gryffindor",
                "Gryffindor",
                "houses",
                &["#740E20", "#AD2439", "#D3A625", "#FFD77D"],
            ),
            (
                "house-slytherin",
                "Slytherin",
                "houses",
                &["#103D2B", "#236B49", "#A8B5BB", "#E0E7E9"],
            ),
            (
                "house-ravenclaw",
                "Ravenclaw",
                "houses",
                &["#102650", "#284D8B", "#A47542", "#D2AA71"],
            ),
            (
                "house-hufflepuff",
                "Hufflepuff",
                "houses",
                &["#211C16", "#8D6521", "#E6B422", "#FFE39A"],
            ),
        ];
        assert_eq!(t.scenes.len(), 12);
        for (i, (id, name, cat, hexes)) in spec.iter().enumerate() {
            let s = &t.scenes[i];
            assert_eq!(
                (s.id.as_str(), s.name.as_str(), s.category.as_str()),
                (*id, *name, *cat)
            );
            let got: Vec<String> = s.palette.iter().map(|c| t.colors[c].hex.clone()).collect();
            assert_eq!(got, *hexes, "{id}");
            let rgb: Vec<Rgb> = hexes.iter().map(|h| Rgb::from_hex(h).unwrap()).collect();
            assert_eq!(t.palette(s), rgb, "{id}");
        }
        // Cranberry in Marquee's RGB format.
        assert_eq!(t.palette(&t.scenes[0])[0], Rgb::new(130, 24, 33));
        assert_eq!(
            l.resolve("christmas-at-hogwarts:yule-ball").unwrap().1.name,
            "The Yule Ball"
        );
    }

    #[test]
    fn role_palettes_and_fallback() {
        let l = lib();
        let (t, s) = l
            .resolve("christmas-at-hogwarts:winter-at-hogwarts")
            .unwrap();
        let hex = |p: Vec<Rgb>| p.iter().map(|c| c.to_hex()).collect::<Vec<_>>();
        assert_eq!(
            hex(t.role_palette(s, Some("roofline"))),
            ["#498ab9", "#f4faff"]
        );
        assert_eq!(
            hex(t.role_palette(s, Some("entrance_lantern"))),
            ["#ffe8bf"]
        );
        // Unmapped role or no role: the primary palette.
        assert_eq!(t.role_palette(s, Some("seasonal_decoration")), t.palette(s));
        assert_eq!(t.role_palette(s, None), t.palette(s));
        assert_eq!(s.level(Some("pathway")), 0.5);
        assert_eq!(s.level(None), 0.65);
        // Hufflepuff charcoal is never a single-colour fill.
        let (t, h) = l.resolve("christmas-at-hogwarts:house-hufflepuff").unwrap();
        assert_eq!(t.palette(h).len(), 4);
        assert_eq!(hex(t.solid_palette(h)), ["#8d6521", "#e6b422", "#ffe39a"]);
    }

    fn base() -> ThemeCollection {
        lib().themes.remove(0)
    }

    #[test]
    fn invalid_definitions_are_reported() {
        let mut t = base();
        t.colors.get_mut("cranberry").unwrap().hex = "#82182".into();
        assert!(t.check().iter().any(|p| p.contains("invalid hex")));

        let mut t = base();
        t.colors.get_mut("cranberry").unwrap().hex = "#GG1821".into();
        assert!(t.check().iter().any(|p| p.contains("invalid hex")));

        let mut t = base();
        let dup = t.scenes[0].clone();
        t.scenes.push(dup);
        assert!(t.check().iter().any(|p| p.contains("duplicate scene id")));

        let mut t = base();
        t.scenes[1].palette.clear();
        assert!(t.check().iter().any(|p| p.contains("empty palette")));

        let mut t = base();
        t.scenes[1].name = " ".into();
        t.scenes[2].description = "".into();
        let p = t.check();
        assert!(p.iter().any(|x| x.contains("missing name")));
        assert!(p.iter().any(|x| x.contains("missing description")));

        let mut t = base();
        t.scenes[0].brightness.insert("roofline".into(), 1.5);
        t.scenes[0].motion = -0.1;
        t.scenes[0]
            .roles
            .insert("garage".into(), vec!["ivory".into()]);
        t.scenes[0].palette.push("tinsel".into());
        let p = t.check().join("\n");
        assert!(p.contains("brightness roofline"));
        assert!(p.contains("motion"));
        assert!(p.contains("unknown role garage"));
        assert!(p.contains("unknown colour tinsel"));

        let mut t = base();
        t.songs.push(SongHint {
            title: "X".into(),
            scene: "nope".into(),
        });
        assert!(t.check().iter().any(|p| p.contains("unknown scene")));
    }

    #[test]
    fn malformed_files_fail_gracefully() {
        assert!(ThemeLibrary::parse("{").is_err());
        assert!(ThemeLibrary::parse(r#"{"id": "x"}"#).is_err());
        let dir = std::env::temp_dir().join(format!("mq-themes-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("themes")).unwrap();
        std::fs::write(dir.join("themes/broken.json"), "{ not json").unwrap();
        let mut bad = base();
        bad.id = "custom".into();
        bad.colors.get_mut("ivory").unwrap().hex = "ivory".into();
        std::fs::write(
            dir.join("themes/custom.json"),
            serde_json::to_string(&bad).unwrap(),
        )
        .unwrap();
        let mut good = base();
        good.id = "my-theme".into();
        std::fs::write(
            dir.join("themes/mine.json"),
            serde_json::to_string(&good).unwrap(),
        )
        .unwrap();
        let mut l = lib();
        l.overlay_dir(&dir, "project", |t| t.check());
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(l.problems.len(), 2, "{:?}", l.problems);
        assert!(l.theme("custom").is_none());
        assert_eq!(l.theme("my-theme").unwrap().source, "project");
        assert_eq!(l.theme("christmas-at-hogwarts").unwrap().source, "builtin");
    }

    #[test]
    fn song_recommendations() {
        let l = lib();
        let first = |t: &str| l.recommend(t).first().map(|(_, s, _)| s.id.clone());
        assert_eq!(first("Hedwig's Theme").as_deref(), Some("hedwigs-flight"));
        assert_eq!(
            first("01 - Hedwigs Theme.mp3").as_deref(),
            Some("hedwigs-flight")
        );
        assert_eq!(
            first("john-williams/03 Christmas Waltz.flac").as_deref(),
            Some("yule-ball")
        );
        assert_eq!(
            first("Pentatonix - Carol of the Bells (Live)").as_deref(),
            Some("spellbound")
        );
        assert_eq!(
            first("O Holy Night").as_deref(),
            Some("christmas-eve-candlelight")
        );
        assert_eq!(first("Jingle Bell Rock"), None);
        assert_eq!(first(""), None);
        assert_eq!(normalize_title("The Christmas Waltz"), "christmas waltz");
    }
}
