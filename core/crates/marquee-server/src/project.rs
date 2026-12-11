//! Project folder store (git-friendly JSON files).
//!
//! ```text
//! project/
//!   layout.json  devices.json  playlists.json  schedules.json  triggers.json  settings.json
//!   sequences/<name>.mqseq
//!   audio/  analysis/<hash>/  render/<seq>/<target>.fseq
//! ```

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::{de::DeserializeOwned, Deserialize, Serialize};

use marquee_model::{Device, Layout, Playlist, Schedule, Sequence, Trigger};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub latitude: f64,
    pub longitude: f64,
    /// IANA time zone for schedules and the show clock ("America/New_York").
    /// Daylight saving follows it. Unset means the server's own time zone.
    #[serde(default)]
    pub time_zone: Option<String>,
    /// UTC offset in minutes for schedule evaluation (DST handled by the host TZ if `use_local_tz`).
    #[serde(default)]
    pub utc_offset_min: i32,
    #[serde(default = "yes")]
    pub use_local_tz: bool,
    #[serde(default = "default_cap")]
    pub strobe_cap_hz: f32,
    /// Global dimmer 0..=1 (HA `number.marquee_master_brightness`).
    #[serde(default = "one_f")]
    pub master_brightness: f32,
    /// Shared rate budgets, e.g. `{"hue-bridge-1": 10}`.
    #[serde(default)]
    pub bridge_rates: std::collections::HashMap<String, f64>,
    #[serde(default)]
    pub music_assistant: Option<MaSettings>,
    /// Audio sink latency per player id (ms), from the A/V calibration wizard.
    #[serde(default)]
    pub audio_latency_ms: std::collections::HashMap<String, f64>,
    /// Address speakers use to fetch show audio (e.g. `http://192.168.1.10:8070`);
    /// guessed from the route to Music Assistant when unset.
    #[serde(default)]
    pub public_url: Option<String>,
    /// Out-of-process drivers: `plugin:<name>` → command line.
    #[serde(default)]
    pub plugins: std::collections::HashMap<String, PluginSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginSpec {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaSettings {
    pub url: String,
    pub token: String,
    #[serde(default)]
    pub player_id: Option<String>,
}

fn yes() -> bool {
    true
}
fn one_f() -> f32 {
    1.0
}
fn default_cap() -> f32 {
    4.0
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            latitude: 40.0,
            longitude: -75.0,
            time_zone: None,
            utc_offset_min: 0,
            use_local_tz: true,
            strobe_cap_hz: 4.0,
            master_brightness: 1.0,
            bridge_rates: Default::default(),
            music_assistant: None,
            audio_latency_ms: Default::default(),
            plugins: Default::default(),
            public_url: None,
        }
    }
}

/// `ecosystem id → connection parameters` (bridge address, tokens, certificates).
pub type Connections =
    std::collections::BTreeMap<String, serde_json::Map<String, serde_json::Value>>;

#[derive(Debug, Clone)]
pub struct Project {
    pub root: PathBuf,
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_ .".contains(c))
        && !name.starts_with('.')
}

impl Project {
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        for d in ["sequences", "audio", "analysis", "render"] {
            std::fs::create_dir_all(root.join(d))
                .with_context(|| format!("creating {}", root.join(d).display()))?;
        }
        Ok(Self { root })
    }

    fn read<T: DeserializeOwned + Default>(&self, file: &str) -> Result<T> {
        let p = self.root.join(file);
        if !p.exists() {
            return Ok(T::default());
        }
        let s = std::fs::read_to_string(&p)?;
        serde_json::from_str(&s).with_context(|| format!("parsing {}", p.display()))
    }

    fn write<T: Serialize>(&self, file: &str, v: &T) -> Result<()> {
        atomic_write(
            &self.root.join(file),
            serde_json::to_string_pretty(v)?.as_bytes(),
        )
    }

    pub fn layout(&self) -> Result<Layout> {
        self.read("layout.json")
    }
    pub fn save_layout(&self, l: &Layout) -> Result<()> {
        self.write("layout.json", l)
    }
    pub fn devices(&self) -> Result<Vec<Device>> {
        self.read("devices.json")
    }
    pub fn save_devices(&self, d: &[Device]) -> Result<()> {
        self.write("devices.json", &d)
    }
    pub fn playlists(&self) -> Result<Vec<Playlist>> {
        self.read("playlists.json")
    }
    pub fn save_playlists(&self, p: &[Playlist]) -> Result<()> {
        self.write("playlists.json", &p)
    }
    pub fn schedules(&self) -> Result<Vec<Schedule>> {
        self.read("schedules.json")
    }
    pub fn save_schedules(&self, s: &[Schedule]) -> Result<()> {
        self.write("schedules.json", &s)
    }
    pub fn triggers(&self) -> Result<Vec<Trigger>> {
        self.read("triggers.json")
    }
    pub fn settings(&self) -> Result<Settings> {
        let p = self.root.join("settings.json");
        if !p.exists() {
            return Ok(Settings::default());
        }
        Ok(serde_json::from_str(&std::fs::read_to_string(p)?)?)
    }
    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        self.write("settings.json", s)
    }

    /// Ecosystem connections (credentials live here, never in devices.json).
    pub fn connections(&self) -> Result<Connections> {
        self.read("connections.json")
    }
    pub fn save_connections(&self, c: &Connections) -> Result<()> {
        let path = self.root.join("connections.json");
        atomic_write(&path, serde_json::to_string_pretty(c)?.as_bytes())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    /// Bundled catalog + `$MARQUEE_CATALOG` + `<project>/catalog`.
    pub fn catalog(&self) -> Result<marquee_model::Catalog> {
        let mut c = marquee_model::Catalog::bundled();
        if let Ok(dir) = std::env::var("MARQUEE_CATALOG") {
            c.overlay_dir(Path::new(&dir))?;
        }
        c.overlay_dir(&self.root.join("catalog"))?;
        Ok(c)
    }

    /// Devices with their ecosystem connection parameters merged into
    /// `config` (in memory only) so drivers and plugins can use them.
    pub fn devices_with_connections(&self) -> Result<Vec<Device>> {
        let conns = self.connections()?;
        let mut devices = self.devices()?;
        for d in devices.iter_mut() {
            let Some(id) = d
                .config
                .get("connection")
                .and_then(|v| v.as_str())
                .map(String::from)
            else {
                continue;
            };
            let (Some(c), Some(cfg)) = (conns.get(&id), d.config.as_object_mut()) else {
                continue;
            };
            for (k, v) in c {
                cfg.entry(k.clone()).or_insert_with(|| v.clone());
            }
        }
        Ok(devices)
    }

    pub fn sequence_names(&self) -> Result<Vec<String>> {
        let mut v: Vec<String> = std::fs::read_dir(self.root.join("sequences"))?
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                e.file_name()
                    .to_str()
                    .and_then(|n| n.strip_suffix(".mqseq"))
                    .map(String::from)
            })
            .collect();
        v.sort();
        Ok(v)
    }

    pub fn sequence(&self, name: &str) -> Result<Sequence> {
        if !valid_name(name) {
            bail!("invalid sequence name");
        }
        let s = std::fs::read_to_string(self.root.join("sequences").join(format!("{name}.mqseq")))
            .with_context(|| format!("sequence {name} not found"))?;
        Ok(Sequence::from_json(&s)?)
    }

    pub fn save_sequence(&self, name: &str, seq: &Sequence) -> Result<()> {
        if !valid_name(name) {
            bail!("invalid sequence name");
        }
        seq.validate()?;
        atomic_write(
            &self.root.join("sequences").join(format!("{name}.mqseq")),
            seq.to_json()?.as_bytes(),
        )
    }

    fn sequence_path(&self, name: &str) -> Result<PathBuf> {
        if !valid_name(name) {
            bail!("sequence names may use letters, numbers, spaces, - and _");
        }
        Ok(self.root.join("sequences").join(format!("{name}.mqseq")))
    }

    /// Point playlist items at `to` (or drop them when `to` is `None`).
    /// Returns the names of the playlists that changed.
    fn repoint_playlists(&self, from: &str, to: Option<&str>) -> Result<Vec<String>> {
        let mut pls = self.playlists()?;
        let mut changed = vec![];
        for pl in pls.iter_mut() {
            let before = pl.items.clone();
            match to {
                Some(t) => {
                    for it in pl.items.iter_mut() {
                        if let marquee_model::PlaylistItem::Sequence { name } = it {
                            if name == from {
                                *name = t.to_string();
                            }
                        }
                    }
                }
                None => pl
                    .items
                    .retain(|it| !matches!(it, marquee_model::PlaylistItem::Sequence { name } if name == from)),
            }
            if pl.items != before {
                changed.push(pl.name.clone());
            }
        }
        if !changed.is_empty() {
            self.save_playlists(&pls)?;
        }
        Ok(changed)
    }

    /// Delete a sequence, its rendered output, and its playlist entries.
    /// Returns the playlists it was removed from.
    pub fn delete_sequence(&self, name: &str) -> Result<Vec<String>> {
        let path = self.sequence_path(name)?;
        if !path.exists() {
            bail!("sequence {name} not found");
        }
        std::fs::remove_file(&path)?;
        let _ = std::fs::remove_dir_all(self.root.join("render").join(name));
        self.repoint_playlists(name, None)
    }

    /// Rename a sequence; playlists follow. Returns the playlists updated.
    pub fn rename_sequence(&self, from: &str, to: &str) -> Result<Vec<String>> {
        let src = self.sequence_path(from)?;
        let dst = self.sequence_path(to)?;
        if from == to {
            return Ok(vec![]);
        }
        if dst.exists() {
            bail!("a sequence called {to} already exists");
        }
        let mut seq = self.sequence(from)?;
        seq.name = to.to_string();
        self.save_sequence(to, &seq)?;
        std::fs::remove_file(&src)?;
        let old = self.root.join("render").join(from);
        if old.exists() {
            let _ = std::fs::rename(&old, self.root.join("render").join(to));
        }
        self.repoint_playlists(from, Some(to))
    }

    /// Copy a sequence under a new name.
    pub fn duplicate_sequence(&self, from: &str, to: &str) -> Result<()> {
        if self.sequence_path(to)?.exists() {
            bail!("a sequence called {to} already exists");
        }
        let mut seq = self.sequence(from)?;
        seq.name = to.to_string();
        self.save_sequence(to, &seq)
    }

    pub fn render_dir(&self, seq: &str) -> Result<PathBuf> {
        let p = self.root.join("render").join(seq);
        std::fs::create_dir_all(&p)?;
        Ok(p)
    }
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp~");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_are_sanitised() {
        assert!(valid_name("Carol of the Bells"));
        assert!(!valid_name("../etc/passwd"));
        assert!(!valid_name(".hidden"));
        assert!(!valid_name(""));
    }
}
