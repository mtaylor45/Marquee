//! Theme library service shared by REST (`/api/themes…`) and MCP
//! (`list_themes`, `get_scene`, `apply_scene`): one place that loads the
//! catalog, shapes it for clients and applies scenes.

use serde::Deserialize;
use serde_json::{json, Value};

use marquee_model::theme::ThemeCollection;
use marquee_model::{Sequence, ThemeLibrary};
use marquee_render::scene::{self, ApplyOpts, Mode, Origin, Scope, Summary};

use crate::project::Project;

/// Bundled collections + `$MARQUEE_CATALOG/themes` + `<project>/catalog/themes`.
/// Invalid files are skipped and listed in `problems`.
pub fn library(p: &Project) -> ThemeLibrary {
    let mut lib = ThemeLibrary::bundled();
    if let Ok(dir) = std::env::var("MARQUEE_CATALOG") {
        lib.overlay_dir(std::path::Path::new(&dir), "user", scene::check);
    }
    lib.overlay_dir(&p.root.join("catalog"), "project", scene::check);
    lib
}

fn color_json(t: &ThemeCollection, id: &str) -> Value {
    let c = &t.colors[id];
    json!({"id": id, "name": c.name, "hex": c.hex, "rgb": c.rgb()})
}

/// A collection with every colour reference resolved, for pickers.
pub fn theme_json(t: &ThemeCollection) -> Value {
    let scenes: Vec<Value> = t
        .scenes
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "key": format!("{}:{}", t.id, s.id),
                "name": s.name,
                "category": s.category,
                "mood": s.mood,
                "description": s.description,
                "choreography": s.choreography,
                "palette": s.palette.iter().map(|c| color_json(t, c)).collect::<Vec<_>>(),
                "unlit": s.unlit,
                "motion": s.motion,
                "brightness": s.brightness,
                "roles": s.roles.iter().map(|(r, ids)| (r.clone(), json!(ids.iter().map(|c| color_json(t, c)).collect::<Vec<_>>()))).collect::<serde_json::Map<_, _>>(),
                "looks": s.looks,
                "applications": s.applications,
                "notes": s.notes,
            })
        })
        .collect();
    json!({
        "id": t.id,
        "name": t.name,
        "version": t.version,
        "description": t.description,
        "source": t.source,
        "categories": t.categories,
        "colors": t.colors,
        "scenes": scenes,
        "songs": t.songs,
    })
}

pub fn recommend_json(lib: &ThemeLibrary, title: &str) -> Value {
    json!(lib
        .recommend(title)
        .into_iter()
        .map(|(t, s, h)| json!({"key": format!("{}:{}", t.id, s.id), "theme": t.name, "scene": s.name, "song": h.title}))
        .collect::<Vec<_>>())
}

/// `POST /api/themes/apply` and MCP `apply_scene` arguments.
#[derive(Debug, Deserialize)]
pub struct ApplyReq {
    /// `theme:scene`.
    pub scene: String,
    pub mode: Mode,
    pub scope: Scope,
    #[serde(default)]
    pub targets: Option<Vec<String>>,
    #[serde(default)]
    pub replace_locked: bool,
}

/// Apply a scene to `seq` (in place) using the project's layout, devices
/// and themes. Nothing is saved here.
pub fn apply(
    p: &Project,
    seq: &mut Sequence,
    req: &ApplyReq,
    origin: Origin,
) -> anyhow::Result<Summary> {
    let lib = library(p);
    let (t, s) = lib.resolve(&req.scene)?;
    let opts = ApplyOpts {
        mode: req.mode,
        scope: req.scope.clone(),
        targets: req.targets.clone(),
        replace_locked: req.replace_locked,
        origin,
    };
    scene::apply(seq, &p.layout()?, &p.devices()?, t, s, &opts).map_err(anyhow::Error::msg)
}
