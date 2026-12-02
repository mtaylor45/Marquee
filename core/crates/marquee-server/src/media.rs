//! Audio served to speakers for show mode.
//!
//! Music Assistant players fetch the song from Marquee, so Marquee knows
//! exactly what's playing. Each play gets an unguessable, expiring link
//! (`/media/<key>/<file>`); speakers can't send the API token, so these
//! links sit outside token auth but only work for the file they were made for.

use std::collections::HashMap;
use std::net::UdpSocket;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Default)]
pub struct MediaKeys(Arc<Mutex<HashMap<String, (PathBuf, Instant)>>>);

const TTL: Duration = Duration::from_secs(6 * 3600);

/// 128 random bits from the OS, hex-encoded.
fn random_key() -> String {
    use std::io::Read;
    let mut b = [0u8; 16];
    if std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut b))
        .is_err()
    {
        // Non-Unix fallback: std's per-process random hasher keys.
        use std::hash::{BuildHasher, Hasher};
        for (i, chunk) in b.chunks_mut(8).enumerate() {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u128(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0)
                    + i as u128,
            );
            chunk.copy_from_slice(&h.finish().to_le_bytes());
        }
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

impl MediaKeys {
    /// Register `path` and return its key.
    pub fn issue(&self, path: PathBuf) -> String {
        let key = random_key();
        let mut m = self.0.lock().unwrap();
        m.retain(|_, (_, at)| at.elapsed() < TTL);
        m.insert(key.clone(), (path, Instant::now()));
        key
    }

    pub fn lookup(&self, key: &str, file: &str) -> Option<PathBuf> {
        let m = self.0.lock().unwrap();
        let (p, at) = m.get(key)?;
        (at.elapsed() < TTL && p.file_name().and_then(|n| n.to_str()) == Some(file))
            .then(|| p.clone())
    }
}

/// The address speakers should use to reach Marquee: `settings.public_url`
/// if set, else this host's IP on the route toward `peer` (the MA server).
pub fn base_url(public_url: Option<&str>, peer_host: &str, port: u16) -> String {
    if let Some(u) = public_url.filter(|u| !u.is_empty()) {
        return u.trim_end_matches('/').to_string();
    }
    let ip = UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| {
            s.connect((peer_host, 9))?;
            s.local_addr()
        })
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "127.0.0.1".into());
    format!("http://{ip}:{port}")
}

/// Host part of a ws:// or http:// URL.
pub fn host_of(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let hostport = rest.split('/').next().unwrap_or(rest);
    if let Some(stripped) = hostport.strip_prefix('[') {
        return stripped.split(']').next().unwrap_or("").to_string();
    }
    hostport.split(':').next().unwrap_or(hostport).to_string()
}

pub fn url_encode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

pub fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Calibration click track: a 2 s count-in of silence, then `clicks` sharp
/// 1 kHz clicks `CLICK_INTERVAL_MS` apart (wide enough that a speaker with
/// a ~2 s buffer, like AirPlay, isn't mistaken for a fast one). Click *k*
/// starts at `CLICK_START_MS + k × CLICK_INTERVAL_MS`. 16-bit mono WAV, 44.1 kHz.
pub const CLICK_START_MS: u32 = 2000;
pub const CLICK_INTERVAL_MS: u32 = 3000;
pub fn click_track(clicks: u32) -> Vec<u8> {
    let sr = 44_100u32;
    let total = sr * (CLICK_START_MS + clicks * CLICK_INTERVAL_MS + 1000) / 1000;
    let mut samples = vec![0i16; total as usize];
    for k in 0..clicks {
        let start = (sr * (CLICK_START_MS + k * CLICK_INTERVAL_MS) / 1000) as usize;
        for i in 0..(sr / 100) as usize {
            let t = i as f32 / sr as f32;
            let env = (-t * 400.0).exp();
            samples[start + i] =
                ((t * 1000.0 * std::f32::consts::TAU).sin() * env * 30_000.0) as i16;
        }
    }
    let data_len = (samples.len() * 2) as u32;
    let mut w = Vec::with_capacity(44 + data_len as usize);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data_len).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&sr.to_le_bytes());
    w.extend_from_slice(&(sr * 2).to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        w.extend_from_slice(&s.to_le_bytes());
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_scoped_to_their_file() {
        let k = MediaKeys::default();
        let key = k.issue(PathBuf::from("/data/audio/song one.mp3"));
        assert_eq!(key.len(), 32);
        assert!(k.lookup(&key, "song one.mp3").is_some());
        assert!(k.lookup(&key, "other.mp3").is_none());
        assert!(k.lookup("nope", "song one.mp3").is_none());
        assert_ne!(k.issue(PathBuf::from("/a")), k.issue(PathBuf::from("/a")));
    }

    #[test]
    fn urls() {
        assert_eq!(host_of("ws://ma.local:8095/ws"), "ma.local");
        assert_eq!(host_of("http://[::1]:8095/ws"), "::1");
        assert_eq!(
            base_url(Some("https://marquee.home/"), "x", 1),
            "https://marquee.home"
        );
        assert!(base_url(None, "127.0.0.1", 8070).ends_with(":8070"));
        assert_eq!(url_encode("song one.mp3"), "song%20one.mp3");
        assert_eq!(url_decode("song%20one.mp3"), "song one.mp3");
    }

    #[test]
    fn click_track_layout() {
        let w = click_track(3);
        assert_eq!(&w[0..4], b"RIFF");
        let sample = |ms: u32| {
            i16::from_le_bytes([
                w[44 + (ms * 441 / 10) as usize * 2],
                w[45 + (ms * 441 / 10) as usize * 2],
            ])
        };
        assert_eq!(sample(1000), 0);
        assert!(sample(2000).abs() < 100, "starts at zero crossing");
        let peak = (0..441)
            .map(|i| {
                i16::from_le_bytes([w[44 + (88200 + i) * 2], w[45 + (88200 + i) * 2]])
                    .unsigned_abs()
            })
            .max()
            .unwrap();
        assert!(peak > 10_000, "click at 2 s: {peak}");
    }
}
