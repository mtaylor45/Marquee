//! Create, edit and delete scenes in project collections
//! (`<project>/catalog/themes/*.json`). Built-in and `$MARQUEE_CATALOG`
//! collections are read-only; duplicating a built-in scene saves an editable
//! copy into the project's "My scenes" collection.
//!
//! Effects already applied from a scene are ordinary effects, so editing or
//! deleting the scene never changes a saved sequence.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Result};
use serde::Deserialize;

use marquee_model::theme::{
    valid_hex, Category, LookSpec, NamedColor, Scene, SceneLooks, ThemeCollection, THEME_SCHEMA,
};

use crate::project::{atomic_write, Project};

/// The collection new scenes go into.
pub const MY_SCENES: &str = "my-scenes";
const MY_CATEGORY: &str = "mine";

/// Why an edit was refused, for the HTTP status.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    NotFound,
    ReadOnly,
    Conflict,
    Invalid,
}

#[derive(Debug)]
pub struct EditError(pub Refusal, pub String);

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

fn err<T>(r: Refusal, m: impl Into<String>) -> std::result::Result<T, EditError> {
    Err(EditError(r, m.into()))
}

/// A scene as the editor sends it: colours inline (name + hex) instead of
/// collection colour ids.
#[derive(Debug, Clone, Deserialize)]
pub struct SceneInput {
    /// Optional on create (derived from the name).
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub mood: Vec<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub choreography: String,
    pub colors: Vec<NamedColor>,
    /// Colours used only by roles or looks (not in the main palette).
    #[serde(default)]
    pub extra_colors: Vec<NamedColor>,
    /// Hex values of palette colours that stand for "dark".
    #[serde(default)]
    pub unlit: Vec<String>,
    pub motion: f32,
    pub brightness: BTreeMap<String, f32>,
    /// Role → colour hexes (each must be in `colors`).
    #[serde(default)]
    pub roles: BTreeMap<String, Vec<String>>,
    pub looks: LooksInput,
    #[serde(default)]
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LooksInput {
    pub calm: LookInput,
    pub lift: LookInput,
    #[serde(default)]
    pub sparkle: Option<LookInput>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LookInput {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub params: BTreeMap<String, marquee_model::sequence::Param>,
    /// Hexes (each must be in the scene's colours).
    #[serde(default)]
    pub colors: Vec<String>,
}

fn themes_dir(p: &Project) -> PathBuf {
    p.root.join("catalog").join("themes")
}

/// The project file holding collection `id`, if there is one.
fn project_file(p: &Project, id: &str) -> Option<PathBuf> {
    let dir = themes_dir(p);
    let direct = dir.join(format!("{id}.json"));
    if direct.exists() {
        return Some(direct);
    }
    std::fs::read_dir(&dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|f| f.extension().is_some_and(|x| x == "json"))
        .find(|f| {
            std::fs::read_to_string(f)
                .ok()
                .and_then(|t| serde_json::from_str::<ThemeCollection>(&t).ok())
                .is_some_and(|c| c.id == id)
        })
}

fn load(path: &Path) -> Result<ThemeCollection> {
    Ok(serde_json::from_str(&std::fs::read_to_string(path)?)?)
}

fn save(path: &Path, t: &ThemeCollection) -> std::result::Result<(), EditError> {
    let problems = marquee_render::scene::check(t);
    if !problems.is_empty() {
        return err(Refusal::Invalid, problems.join("; "));
    }
    let mut out = t.clone();
    out.source = String::new();
    let mut v =
        serde_json::to_value(&out).map_err(|e| EditError(Refusal::Invalid, e.to_string()))?;
    if let Some(o) = v.as_object_mut() {
        o.remove("source");
    }
    let text =
        serde_json::to_string_pretty(&v).map_err(|e| EditError(Refusal::Invalid, e.to_string()))?;
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| EditError(Refusal::Invalid, e.to_string()))?;
    }
    atomic_write(path, text.as_bytes()).map_err(|e| EditError(Refusal::Invalid, e.to_string()))
}

/// Open an editable collection, creating "My scenes" on first use.
fn open(p: &Project, theme: &str) -> std::result::Result<(PathBuf, ThemeCollection), EditError> {
    if let Some(path) = project_file(p, theme) {
        let t = load(&path).map_err(|e| EditError(Refusal::Invalid, format!("{theme}: {e}")))?;
        return Ok((path, t));
    }
    if theme == MY_SCENES {
        return Ok((
            themes_dir(p).join(format!("{MY_SCENES}.json")),
            ThemeCollection {
                schema: THEME_SCHEMA,
                id: MY_SCENES.into(),
                name: "My scenes".into(),
                version: 1,
                description: "Scenes made in this project.".into(),
                categories: vec![Category {
                    id: MY_CATEGORY.into(),
                    name: "My scenes".into(),
                }],
                colors: BTreeMap::new(),
                scenes: vec![],
                songs: vec![],
                source: "project".into(),
            },
        ));
    }
    let lib = crate::themes::library(p);
    if lib.theme(theme).is_some() {
        err(
            Refusal::ReadOnly,
            format!("{theme} is built in and can't be changed; duplicate a scene to edit a copy"),
        )
    } else {
        err(Refusal::NotFound, format!("no theme collection {theme}"))
    }
}

/// `"Frosty Night!"` → `"frosty-night"`.
pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() {
        "scene".into()
    } else {
        out
    }
}

fn unique(base: &str, taken: &BTreeSet<String>) -> String {
    if !taken.contains(base) {
        return base.into();
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|c| !taken.contains(c))
        .unwrap()
}

/// Turn the editor's input into a stored scene, adding its colours to the
/// collection (reusing an identical name+hex) and returning the scene.
fn build(
    t: &mut ThemeCollection,
    id: String,
    category: String,
    s: &SceneInput,
) -> std::result::Result<Scene, EditError> {
    if s.colors.is_empty() {
        return err(Refusal::Invalid, "a scene needs at least one colour");
    }
    let mut by_hex: BTreeMap<String, String> = BTreeMap::new();
    let mut palette = vec![];
    let n_palette = s.colors.len();
    for (i, c) in s.colors.iter().chain(s.extra_colors.iter()).enumerate() {
        let hex = c.hex.trim().to_uppercase();
        if !valid_hex(&hex) {
            return err(
                Refusal::Invalid,
                format!("{:?} is not a colour like #1A2B3C", c.hex),
            );
        }
        let name = if c.name.trim().is_empty() {
            hex.clone()
        } else {
            c.name.trim().to_string()
        };
        let cid = match t
            .colors
            .iter()
            .find(|(_, x)| x.hex.eq_ignore_ascii_case(&hex) && x.name == name)
        {
            Some((k, _)) => k.clone(),
            None => {
                let taken: BTreeSet<String> = t.colors.keys().cloned().collect();
                let k = unique(&slug(&name), &taken);
                t.colors.insert(
                    k.clone(),
                    NamedColor {
                        name,
                        hex: hex.clone(),
                    },
                );
                k
            }
        };
        if i < n_palette && !palette.contains(&cid) {
            palette.push(cid.clone());
        }
        by_hex.entry(hex).or_insert(cid);
    }
    let lookup = |hex: &String, what: &str| -> std::result::Result<String, EditError> {
        by_hex
            .get(&hex.trim().to_uppercase())
            .cloned()
            .ok_or_else(|| {
                EditError(
                    Refusal::Invalid,
                    format!("{what} colour {hex} is not one of the scene's colours"),
                )
            })
    };
    let ids = |hexes: &[String], what: &str| {
        hexes
            .iter()
            .map(|h| lookup(h, what))
            .collect::<std::result::Result<Vec<_>, _>>()
    };
    let look = |l: &LookInput, what: &str| -> std::result::Result<LookSpec, EditError> {
        Ok(LookSpec {
            kind: l.kind.clone(),
            params: l.params.clone(),
            colors: ids(&l.colors, what)?,
        })
    };
    let mut roles = BTreeMap::new();
    for (r, hexes) in &s.roles {
        if !hexes.is_empty() {
            roles.insert(r.clone(), ids(hexes, r)?);
        }
    }
    let mood: Vec<String> = s
        .mood
        .iter()
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty())
        .collect();
    Ok(Scene {
        id,
        name: s.name.trim().to_string(),
        category,
        description: if s.description.trim().is_empty() {
            s.name.trim().to_string()
        } else {
            s.description.trim().to_string()
        },
        choreography: s.choreography.trim().to_string(),
        mood,
        palette,
        unlit: ids(&s.unlit, "unlit")?,
        motion: s.motion,
        brightness: s.brightness.clone(),
        roles,
        looks: SceneLooks {
            calm: look(&s.looks.calm, "calm")?,
            lift: look(&s.looks.lift, "lift")?,
            sparkle: s
                .looks
                .sparkle
                .as_ref()
                .map(|l| look(l, "sparkle"))
                .transpose()?,
        },
        applications: vec![],
        notes: s.notes.clone(),
    })
}

/// Drop colours no scene uses any more.
fn prune_colors(t: &mut ThemeCollection) {
    let mut used = BTreeSet::new();
    for s in &t.scenes {
        used.extend(s.palette.iter().cloned());
        used.extend(s.unlit.iter().cloned());
        used.extend(s.roles.values().flatten().cloned());
        for l in [
            Some(&s.looks.calm),
            Some(&s.looks.lift),
            s.looks.sparkle.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            used.extend(l.colors.iter().cloned());
        }
    }
    t.colors.retain(|k, _| used.contains(k));
}

fn category_for(t: &ThemeCollection) -> String {
    t.categories
        .first()
        .map(|c| c.id.clone())
        .unwrap_or_default()
}

/// Add a scene. Returns its `theme:scene` key.
pub fn create(p: &Project, theme: &str, s: &SceneInput) -> std::result::Result<String, EditError> {
    if s.name.trim().is_empty() {
        return err(Refusal::Invalid, "give the scene a name");
    }
    let (path, mut t) = open(p, theme)?;
    let taken: BTreeSet<String> = t.scenes.iter().map(|x| x.id.clone()).collect();
    let id = match &s.id {
        Some(id) if taken.contains(id) => {
            return err(
                Refusal::Conflict,
                format!("{theme} already has a scene {id}"),
            )
        }
        Some(id) => id.clone(),
        None => unique(&slug(&s.name), &taken),
    };
    let cat = category_for(&t);
    let scene = build(&mut t, id.clone(), cat, s)?;
    t.scenes.push(scene);
    t.version += 1;
    save(&path, &t)?;
    Ok(format!("{}:{id}", t.id))
}

/// Replace a scene (same id; its category is kept).
pub fn update(
    p: &Project,
    theme: &str,
    scene: &str,
    s: &SceneInput,
) -> std::result::Result<String, EditError> {
    if s.name.trim().is_empty() {
        return err(Refusal::Invalid, "give the scene a name");
    }
    let (path, mut t) = open(p, theme)?;
    let Some(i) = t.scenes.iter().position(|x| x.id == scene) else {
        return err(Refusal::NotFound, format!("{theme} has no scene {scene}"));
    };
    let cat = t.scenes[i].category.clone();
    let new = build(&mut t, scene.to_string(), cat, s)?;
    t.scenes[i] = new;
    prune_colors(&mut t);
    t.version += 1;
    save(&path, &t)?;
    Ok(format!("{}:{scene}", t.id))
}

/// Delete a scene. Deleting the last scene removes the collection file.
/// Returns whether the whole collection went.
pub fn delete(p: &Project, theme: &str, scene: &str) -> std::result::Result<bool, EditError> {
    let Some(path) = project_file(p, theme) else {
        return open(p, theme)
            .and_then(|_| err(Refusal::NotFound, format!("{theme} has no scene {scene}")));
    };
    let mut t = load(&path).map_err(|e| EditError(Refusal::Invalid, e.to_string()))?;
    let before = t.scenes.len();
    t.scenes.retain(|x| x.id != scene);
    if t.scenes.len() == before {
        return err(Refusal::NotFound, format!("{theme} has no scene {scene}"));
    }
    if t.scenes.is_empty() {
        std::fs::remove_file(&path).map_err(|e| EditError(Refusal::Invalid, e.to_string()))?;
        return Ok(true);
    }
    t.songs.retain(|h| h.scene != scene);
    prune_colors(&mut t);
    t.version += 1;
    save(&path, &t)?;
    Ok(false)
}

/// Delete a whole project collection.
pub fn delete_collection(p: &Project, theme: &str) -> std::result::Result<(), EditError> {
    match project_file(p, theme) {
        Some(path) => {
            std::fs::remove_file(path).map_err(|e| EditError(Refusal::Invalid, e.to_string()))
        }
        None => open(p, theme)
            .and_then(|_| err(Refusal::NotFound, format!("no theme collection {theme}"))),
    }
}

/// How many saved sequences have effects from this scene (provenance only).
pub fn usage(p: &Project, theme: &str, scene: &str) -> Result<Vec<String>> {
    let mut out = vec![];
    for n in p.sequence_names()? {
        let seq = p.sequence(&n).map_err(|e| anyhow!("{n}: {e}"))?;
        if seq.effects().any(|e| {
            e.scene
                .as_ref()
                .is_some_and(|r| r.theme == theme && r.scene == scene)
        }) {
            out.push(n);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slug("Frosty Night!"), "frosty-night");
        assert_eq!(slug("  ✨ "), "scene");
        assert_eq!(slug("Gold & Red"), "gold-red");
        let taken: BTreeSet<String> = ["a".to_string(), "a-2".to_string()].into();
        assert_eq!(unique("a", &taken), "a-3");
    }
}
