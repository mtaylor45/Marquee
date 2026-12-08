//! The project's music library: `<project>/audio/`, which may be an NFS
//! mount of a whole collection with `Artist/Album/Track.flac` subfolders.
//!
//! Songs are referenced by their path relative to that folder. Paths may
//! contain ordinary song-title characters (apostrophes, parentheses, `&`,
//! accents…) but can never point outside the folder: `..`, absolute paths,
//! hidden components and symlinks that resolve elsewhere are refused.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use serde::Serialize;

pub const AUDIO_EXTS: &[&str] = &[
    "mp3", "flac", "m4a", "aac", "ogg", "oga", "opus", "wav", "aiff", "aif", "wma",
];

/// Listing a large NFS library takes a while; reuse it for this long.
const INDEX_TTL: Duration = Duration::from_secs(600);
const MAX_DEPTH: usize = 12;
const MAX_FILES: usize = 250_000;

pub fn is_audio(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| AUDIO_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// Syntax check for a song path relative to the library (no filesystem access).
pub fn valid_rel_path(rel: &str) -> bool {
    if rel.is_empty()
        || rel.len() > 1024
        || rel.chars().any(|c| c.is_control())
        || rel.contains('\\')
    {
        return false;
    }
    // Check the raw segments: Path::components would quietly drop "." parts.
    rel.split('/')
        .all(|seg| !seg.is_empty() && !seg.starts_with('.'))
        && Path::new(rel)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}

/// Resolve a song path to an existing audio file inside the library.
pub fn resolve(project_root: &Path, rel: &str) -> Result<PathBuf> {
    if !valid_rel_path(rel) {
        bail!("song path {rel:?} isn't allowed");
    }
    let root = project_root.join("audio");
    let path = root.join(rel);
    if !is_audio(&path) {
        bail!("{rel} isn't an audio file Marquee can play");
    }
    let real = path
        .canonicalize()
        .map_err(|_| anyhow!("{rel} isn't in the music library"))?;
    let real_root = root
        .canonicalize()
        .map_err(|_| anyhow!("the music library folder is missing"))?;
    if !real.starts_with(&real_root) {
        bail!("{rel} points outside the music library");
    }
    if !real.is_file() {
        bail!("{rel} isn't a file");
    }
    Ok(path)
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Song {
    /// Path relative to the library, `/`-separated.
    pub path: String,
    pub size: u64,
}

type Index = Arc<Vec<Song>>;

fn cache() -> &'static Mutex<HashMap<PathBuf, (Instant, Index)>> {
    static C: OnceLock<Mutex<HashMap<PathBuf, (Instant, Index)>>> = OnceLock::new();
    C.get_or_init(Default::default)
}

/// Walk the library (hidden entries and symlinked folders skipped).
pub fn scan(root: &Path) -> Vec<Song> {
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let name = e.file_name();
            if name.to_string_lossy().starts_with('.') {
                continue;
            }
            let Ok(ft) = e.file_type() else { continue };
            let p = e.path();
            if ft.is_dir() {
                if depth < MAX_DEPTH {
                    stack.push((p, depth + 1));
                }
            } else if (ft.is_file() || ft.is_symlink()) && is_audio(&p) {
                let Ok(rel) = p.strip_prefix(root) else {
                    continue;
                };
                let rel = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/");
                let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                out.push(Song { path: rel, size });
                if out.len() >= MAX_FILES {
                    tracing::warn!(root = %root.display(), "music library has more than {MAX_FILES} files; search covers the first {MAX_FILES}");
                    return out;
                }
            }
        }
    }
    out.sort_by_key(|s| s.path.to_lowercase());
    out
}

/// The library index, cached for 10 minutes unless `refresh`.
pub fn index(project_root: &Path, refresh: bool) -> Index {
    let root = project_root.join("audio");
    if !refresh {
        if let Some((at, idx)) = cache().lock().unwrap().get(&root) {
            if at.elapsed() < INDEX_TTL {
                return idx.clone();
            }
        }
    }
    let idx: Index = Arc::new(scan(&root));
    cache()
        .lock()
        .unwrap()
        .insert(root, (Instant::now(), idx.clone()));
    idx
}

/// Songs whose path contains every word of `query` (case-insensitive).
/// Matches in the file name rank above matches only in folder names.
pub fn search(songs: &[Song], query: &str, limit: usize) -> (Vec<Song>, usize) {
    let terms: Vec<String> = query.split_whitespace().map(|t| t.to_lowercase()).collect();
    let mut hits: Vec<(u8, &Song)> = songs
        .iter()
        .filter_map(|s| {
            let lp = s.path.to_lowercase();
            if !terms.iter().all(|t| lp.contains(t.as_str())) {
                return None;
            }
            let file = lp.rsplit('/').next().unwrap_or(&lp);
            let in_name = terms.iter().filter(|t| file.contains(t.as_str())).count();
            Some(((terms.len() - in_name) as u8, s))
        })
        .collect();
    let total = hits.len();
    hits.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.path.to_lowercase().cmp(&b.1.path.to_lowercase()))
    });
    (
        hits.into_iter()
            .take(limit)
            .map(|(_, s)| s.clone())
            .collect(),
        total,
    )
}

/// A sequence name suggested from a song path: its file name without the
/// extension or track number, reduced to the characters sequence names allow.
pub fn suggest_sequence_name(rel: &str) -> String {
    let file = rel.rsplit('/').next().unwrap_or(rel);
    let stem = file.rsplit_once('.').map(|(s, _)| s).unwrap_or(file);
    let stem = stem.trim_start_matches(|c: char| {
        c.is_ascii_digit() || c == ' ' || c == '-' || c == '.' || c == '_'
    });
    let cleaned: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "-_ ".contains(c) {
                c
            } else {
                ' '
            }
        })
        .collect();
    let name = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let name: String = name.chars().take(100).collect();
    if name.is_empty() {
        "Untitled".into()
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_rules() {
        for ok in [
            "song.mp3",
            "Mariah Carey/Merry Christmas (Deluxe)/02 All I Want for Christmas Is You.flac",
            "Rockin' Around & Around/track.m4a",
            "Beyoncé/Ave Maria.mp3",
        ] {
            assert!(valid_rel_path(ok), "{ok}");
        }
        for bad in [
            "",
            "../etc/passwd",
            "/etc/passwd",
            "a/../../b.mp3",
            ".hidden/x.mp3",
            "a/./b.mp3",
            "a\\b.mp3",
            "a\nb.mp3",
        ] {
            assert!(!valid_rel_path(bad), "{bad:?}");
        }
    }

    #[test]
    fn resolve_scan_and_search() {
        let root = std::env::temp_dir().join(format!("mq-lib-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let lib = root.join("audio");
        std::fs::create_dir_all(lib.join("Mariah Carey/Merry Christmas")).unwrap();
        std::fs::create_dir_all(lib.join(".trash")).unwrap();
        std::fs::write(
            lib.join("Mariah Carey/Merry Christmas/02 All I Want for Christmas Is You.flac"),
            b"x",
        )
        .unwrap();
        std::fs::write(lib.join("Mariah Carey/Merry Christmas/cover.jpg"), b"x").unwrap();
        std::fs::write(lib.join("Carol of the Bells.mp3"), b"x").unwrap();
        std::fs::write(lib.join(".trash/old.mp3"), b"x").unwrap();
        std::fs::write(root.join("secret.mp3"), b"x").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("secret.mp3"), lib.join("escape.mp3")).unwrap();

        assert!(resolve(
            &root,
            "Mariah Carey/Merry Christmas/02 All I Want for Christmas Is You.flac"
        )
        .is_ok());
        assert!(
            resolve(&root, "Mariah Carey/Merry Christmas/cover.jpg").is_err(),
            "not audio"
        );
        assert!(resolve(&root, "missing.mp3").is_err());
        #[cfg(unix)]
        assert!(resolve(&root, "escape.mp3")
            .unwrap_err()
            .to_string()
            .contains("outside"));

        let songs = scan(&lib);
        let paths: Vec<_> = songs.iter().map(|s| s.path.as_str()).collect();
        assert!(paths.contains(&"Carol of the Bells.mp3"));
        assert!(
            paths.contains(&"Mariah Carey/Merry Christmas/02 All I Want for Christmas Is You.flac")
        );
        assert!(!paths
            .iter()
            .any(|p| p.contains(".trash") || p.ends_with(".jpg")));

        let (hits, total) = search(&songs, "christmas mariah", 10);
        assert_eq!(total, 1);
        assert!(hits[0].path.ends_with("Is You.flac"));
        let (hits, _) = search(&songs, "BELLS", 10);
        assert_eq!(hits[0].path, "Carol of the Bells.mp3");
        let (all, total) = search(&songs, "", 2);
        assert_eq!((all.len(), total), (2, songs.len()));

        std::fs::write(lib.join("New Song.mp3"), b"x").unwrap();
        assert!(
            index(&root, true).iter().any(|s| s.path == "New Song.mp3"),
            "refresh rescans"
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn sequence_name_suggestions() {
        assert_eq!(
            suggest_sequence_name(
                "Mariah Carey/Merry Christmas/02 All I Want for Christmas Is You.flac"
            ),
            "All I Want for Christmas Is You"
        );
        assert_eq!(
            suggest_sequence_name("Rockin' Around the Christmas Tree (Live).mp3"),
            "Rockin Around the Christmas Tree Live"
        );
        assert_eq!(suggest_sequence_name("01 - Intro.mp3"), "Intro");
        assert_eq!(suggest_sequence_name("123.mp3"), "Untitled");
    }
}
