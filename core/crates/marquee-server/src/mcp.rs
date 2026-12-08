//! Minimal MCP server (JSON-RPC 2.0 over `POST /mcp`, streamable-HTTP style,
//! single JSON responses). Tools mirror what an LLM sequencer needs:
//! `get_layout`, `get_analysis`, `list_sequences`, `add_effects`,
//! `render_preview`, `get_frame_stats`, and the scene library:
//! `list_themes`, `get_scene`, `apply_scene`.

use serde_json::{json, Value};

use marquee_model::sequence::Layer;
use marquee_model::EffectInstance;
use marquee_render::{render_show, DegradeOptions};

use crate::project::Project;
use crate::stats::frame_stats;

pub fn tools() -> Value {
    json!([
        {"name": "get_layout", "description": "Fixtures (with node counts, type, tier), groups and devices (driver, tier, max rate).", "inputSchema": {"type": "object", "properties": {}}},
        {"name": "list_sequences", "description": "Names of sequences in the project.", "inputSchema": {"type": "object", "properties": {}}},
        {"name": "get_analysis", "description": "Audio analysis for a sequence: timing tracks (beats, bars, sections, words, onsets) and the analysis JSON if present.", "inputSchema": {"type": "object", "properties": {"sequence": {"type": "string"}}, "required": ["sequence"]}},
        {"name": "add_effects", "description": "Append effects to a generated layer. Effects: {type, target, start_ms, end_ms, params, palette:{colors:[{r,g,b}]}}. Locked effects are never overwritten; overlapping a locked effect is rejected.", "inputSchema": {"type": "object", "properties": {"sequence": {"type": "string"}, "layer": {"type": "string"}, "effects": {"type": "array"}}, "required": ["sequence", "effects"]}},
        {"name": "render_preview", "description": "Render and compile for every device; returns per-device tier and event counts (what each light will actually do).", "inputSchema": {"type": "object", "properties": {"sequence": {"type": "string"}}, "required": ["sequence"]}},
        {"name": "list_themes", "description": "Theme collections and their scenes (id theme:scene, name, category, mood, palette colours in order).", "inputSchema": {"type": "object", "properties": {}}},
        {"name": "get_scene", "description": "One scene in full: ordered palette (name, hex, rgb), role palettes, brightness per role, relative motion 0..1, effect preferences (looks) and notes.", "inputSchema": {"type": "object", "properties": {"scene": {"type": "string", "description": "theme:scene, e.g. christmas-at-hogwarts:yule-ball"}}, "required": ["scene"]}},
        {"name": "apply_scene", "description": "Apply a scene to a saved sequence. mode: palette (recolour only) or full (scene effects, brightness, motion). scope: {kind: effect, effect: id} | {kind: section, index} | {kind: range, start_ms, end_ms} | {kind: sequence}; or pass section (index into the sections timing track) instead of scope. targets: fixture/group ids (default every light). Locked (hand-edited) effects are never changed; new effects go to an unlocked generated layer. Saves and returns a summary.", "inputSchema": {"type": "object", "properties": {"sequence": {"type": "string"}, "scene": {"type": "string"}, "mode": {"type": "string", "enum": ["palette", "full"]}, "scope": {"type": "object"}, "section": {"type": "integer"}, "targets": {"type": "array", "items": {"type": "string"}}}, "required": ["sequence", "scene", "mode"]}},
        {"name": "get_frame_stats", "description": "Per-fixture brightness, coverage and colourfulness per time window.", "inputSchema": {"type": "object", "properties": {"sequence": {"type": "string"}, "window_ms": {"type": "integer"}, "start_ms": {"type": "integer"}, "end_ms": {"type": "integer"}}, "required": ["sequence"]}}
    ])
}

fn text(v: Value) -> Value {
    json!({"content": [{"type": "text", "text": v.to_string()}]})
}

fn call_tool(p: &Project, name: &str, a: &Value) -> anyhow::Result<Value> {
    let seq_name = || {
        a.get("sequence")
            .and_then(|s| s.as_str())
            .ok_or_else(|| anyhow::anyhow!("sequence required"))
    };
    Ok(match name {
        "get_layout" => {
            let l = p.layout()?;
            let d = p.devices()?;
            json!({
                "fixtures": l.fixtures.iter().map(|f| json!({"id": f.id, "name": f.name, "type": f.kind, "nodes": f.nodes.len(), "devices": f.map.iter().map(|m| &m.device).collect::<Vec<_>>()})).collect::<Vec<_>>(),
                "groups": l.groups,
                "devices": d.iter().map(|d| json!({"id": d.id, "driver": d.driver, "tier": d.tier, "cells": d.cells(), "max_rate_hz": d.timing.max_rate_hz})).collect::<Vec<_>>(),
                "effects": marquee_render::effects::EFFECTS,
            })
        }
        "list_sequences" => json!(p.sequence_names()?),
        "get_analysis" => {
            let s = p.sequence(seq_name()?)?;
            let analysis = s
                .audio_hash
                .as_ref()
                .map(|h| p.root.join("analysis").join(h).join("analysis.json"))
                .filter(|f| f.exists())
                .and_then(|f| std::fs::read_to_string(f).ok())
                .and_then(|t| serde_json::from_str::<Value>(&t).ok());
            json!({"duration_ms": s.duration_ms, "timing_tracks": s.timing_tracks, "analysis": analysis})
        }
        "add_effects" => {
            let name = seq_name()?;
            let mut s = p.sequence(name)?;
            let layer_name = a
                .get("layer")
                .and_then(|l| l.as_str())
                .unwrap_or("AI (mcp)")
                .to_string();
            let mut new: Vec<EffectInstance> = Vec::new();
            let base = s.effects().count();
            for (i, e) in a
                .get("effects")
                .and_then(|e| e.as_array())
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .enumerate()
            {
                let mut v = e;
                if v.get("id").is_none() {
                    v["id"] = json!(format!("mcp-{}", base + i + 1));
                }
                let mut fx: EffectInstance = serde_json::from_value(v)?;
                fx.locked = false;
                fx.generated_by = Some("mcp".into());
                if s.effects().any(|k| {
                    k.locked
                        && k.target == fx.target
                        && fx.start_ms < k.end_ms
                        && k.start_ms < fx.end_ms
                }) {
                    anyhow::bail!(
                        "effect {} overlaps a locked (human-edited) effect on {}",
                        fx.id,
                        fx.target
                    );
                }
                new.push(fx);
            }
            let n = new.len();
            match s.layers.iter_mut().find(|l| l.name == layer_name) {
                Some(l) => l.effects.extend(new),
                None => s.layers.push(Layer {
                    name: layer_name,
                    blend: Default::default(),
                    opacity: 1.0,
                    effects: new,
                    generated: true,
                }),
            }
            p.save_sequence(name, &s)?;
            json!({"added": n})
        }
        "render_preview" => {
            let s = p.sequence(seq_name()?)?;
            let devices = p.devices()?;
            let show = render_show(&p.layout()?, &devices, &s, &DegradeOptions::default());
            json!(devices.iter().map(|d| json!({"device": d.id, "tier": d.tier, "events": show.programs.get(&d.id).map(|x| x.len()).unwrap_or(0)})).collect::<Vec<_>>())
        }
        "get_frame_stats" => {
            let s = p.sequence(seq_name()?)?;
            let w = a.get("window_ms").and_then(|v| v.as_u64()).unwrap_or(1000) as u32;
            let st = a.get("start_ms").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let en = a
                .get("end_ms")
                .and_then(|v| v.as_u64())
                .map(|v| v as u32)
                .unwrap_or(s.duration_ms);
            serde_json::to_value(frame_stats(&p.layout()?, &s, w, st, en))?
        }
        "list_themes" => {
            let lib = crate::themes::library(p);
            json!({
                "themes": lib.themes.iter().map(|t| json!({
                    "id": t.id, "name": t.name, "description": t.description, "source": t.source,
                    "scenes": t.scenes.iter().map(|s| json!({
                        "scene": format!("{}:{}", t.id, s.id), "name": s.name, "category": s.category, "mood": s.mood,
                        "palette": s.palette.iter().map(|c| &t.colors[c].hex).collect::<Vec<_>>(),
                    })).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
                "problems": lib.problems,
            })
        }
        "get_scene" => {
            let key = a
                .get("scene")
                .and_then(|s| s.as_str())
                .ok_or_else(|| anyhow::anyhow!("scene required"))?;
            let lib = crate::themes::library(p);
            let (t, sc) = lib.resolve(key)?;
            let full = crate::themes::theme_json(t);
            let scene = full["scenes"]
                .as_array()
                .and_then(|v| v.iter().find(|x| x["id"] == sc.id.as_str()))
                .cloned();
            json!({"theme": {"id": t.id, "name": t.name, "version": t.version}, "scene": scene})
        }
        "apply_scene" => {
            let name = seq_name()?;
            let mut s = p.sequence(name)?;
            let mut args = a.clone();
            if args.get("scope").is_none() {
                args["scope"] = match a.get("section").and_then(|v| v.as_u64()) {
                    Some(i) => json!({"kind": "section", "index": i}),
                    None => json!({"kind": "sequence"}),
                };
            }
            let req: crate::themes::ApplyReq = serde_json::from_value(args)?;
            let summary =
                crate::themes::apply(p, &mut s, &req, marquee_render::scene::Origin::Mcp)?;
            p.save_sequence(name, &s)?;
            serde_json::to_value(summary)?
        }
        other => anyhow::bail!("unknown tool {other}"),
    })
}

/// Handle one JSON-RPC request; `None` for notifications.
pub fn handle(p: &Project, req: &Value) -> Option<Value> {
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or(Value::Null);
    let result: Result<Value, (i64, String)> = match method {
        "initialize" => Ok(json!({
            "protocolVersion": params.get("protocolVersion").cloned().unwrap_or(json!("2025-06-18")),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "marquee", "version": env!("CARGO_PKG_VERSION")}
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tools()})),
        "tools/call" => {
            let name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            match call_tool(p, name, &args) {
                Ok(v) => Ok(text(v)),
                Err(e) => Ok(
                    json!({"content": [{"type": "text", "text": e.to_string()}], "isError": true}),
                ),
            }
        }
        m if m.starts_with("notifications/") => return None,
        _ => Err((-32601, format!("method not found: {method}"))),
    };
    id.as_ref()?;
    Some(match result {
        Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
        Err((code, msg)) => {
            json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": msg}})
        }
    })
}
