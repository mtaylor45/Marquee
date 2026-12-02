//! Clean-room FSEQ reader/writer.
//!
//! Implemented from the publicly documented layout (FPP documentation and
//! independent format write-ups), not from GPL source.
//!
//! v2 header (little-endian, 32 bytes):
//!
//! | off | size | field |
//! |-----|------|-------|
//! | 0   | 4    | magic `PSEQ` |
//! | 4   | 2    | channel data offset |
//! | 6   | 1    | minor version |
//! | 7   | 1    | major version (2) |
//! | 8   | 2    | header length (offset of variable headers) |
//! | 10  | 4    | channels per frame |
//! | 14  | 4    | frame count |
//! | 18  | 1    | step time ms |
//! | 19  | 1    | flags (0) |
//! | 20  | 1    | compression (low nibble: 0 none, 1 zstd, 2 zlib) |
//! | 21  | 1    | compression block count |
//! | 22  | 1    | sparse range count |
//! | 23  | 1    | reserved |
//! | 24  | 8    | unique id |
//!
//! followed by `blocks × (u32 first_frame, u32 compressed_len)`,
//! `ranges × (u24 start, u24 count)`, variable headers
//! (`u16 len, 2-char code, data`), then channel data.

use std::io::{Read, Write};

#[derive(Debug, thiserror::Error)]
pub enum FseqError {
    #[error("not an FSEQ file")]
    BadMagic,
    #[error("unsupported FSEQ version {0}.{1}")]
    Version(u8, u8),
    #[error("unsupported compression {0}")]
    Compression(u8),
    #[error("truncated or inconsistent file: {0}")]
    Corrupt(String),
    #[error("invalid argument: {0}")]
    Arg(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, FseqError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compression {
    None,
    Zstd,
    Zlib,
}

impl Compression {
    fn code(self) -> u8 {
        match self {
            Compression::None => 0,
            Compression::Zstd => 1,
            Compression::Zlib => 2,
        }
    }
    fn from_code(c: u8) -> Result<Self> {
        Ok(match c {
            0 => Compression::None,
            1 => Compression::Zstd,
            2 => Compression::Zlib,
            o => return Err(FseqError::Compression(o)),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Version {
    V1,
    V2,
}

/// A sparse channel range (0-based start, count) taken from the full channel space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SparseRange {
    pub start: u32,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VarHeader {
    pub code: [u8; 2],
    pub data: Vec<u8>,
}

impl VarHeader {
    /// Media filename header (`mf`), NUL-terminated as players expect.
    pub fn media(name: &str) -> Self {
        let mut data = name.as_bytes().to_vec();
        data.push(0);
        Self { code: *b"mf", data }
    }
    /// Sequence producer header (`sp`).
    pub fn producer(name: &str) -> Self {
        let mut data = name.as_bytes().to_vec();
        data.push(0);
        Self { code: *b"sp", data }
    }
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.data)
            .trim_end_matches('\0')
            .to_string()
    }
}

/// An in-memory FSEQ: `frames × channels` bytes, row-major.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fseq {
    pub step_ms: u8,
    pub channels: u32,
    pub frames: u32,
    pub data: Vec<u8>,
    pub headers: Vec<VarHeader>,
    /// Ranges stored in the file; empty = all channels. Channel data in
    /// `data` is always the *stored* layout (sparse ranges concatenated).
    pub sparse: Vec<SparseRange>,
    pub unique_id: u64,
}

impl Fseq {
    pub fn new(channels: u32, frames: u32, step_ms: u8) -> Self {
        Self {
            step_ms,
            channels,
            frames,
            data: vec![0; channels as usize * frames as usize],
            headers: vec![],
            sparse: vec![],
            unique_id: 0,
        }
    }

    pub fn frame(&self, i: u32) -> &[u8] {
        let c = self.channels as usize;
        &self.data[i as usize * c..(i as usize + 1) * c]
    }

    pub fn frame_mut(&mut self, i: u32) -> &mut [u8] {
        let c = self.channels as usize;
        &mut self.data[i as usize * c..(i as usize + 1) * c]
    }

    pub fn header(&self, code: &[u8; 2]) -> Option<&VarHeader> {
        self.headers.iter().find(|h| &h.code == code)
    }

    /// Restrict to the given ranges of the full channel space (e.g. a single
    /// controller's universes for an FPP remote). Returns a new sparse FSEQ.
    pub fn to_sparse(&self, ranges: &[SparseRange]) -> Result<Fseq> {
        if !self.sparse.is_empty() {
            return Err(FseqError::Arg("already sparse".into()));
        }
        for r in ranges {
            if r.start + r.count > self.channels || r.count == 0 {
                return Err(FseqError::Arg(format!(
                    "range {}+{} outside {} channels",
                    r.start, r.count, self.channels
                )));
            }
        }
        let stored: u32 = ranges.iter().map(|r| r.count).sum();
        let mut out = Fseq::new(stored, self.frames, self.step_ms);
        out.headers = self.headers.clone();
        out.sparse = ranges.to_vec();
        out.unique_id = self.unique_id;
        for f in 0..self.frames {
            let src = self.frame(f).to_vec();
            let dst = out.frame_mut(f);
            let mut o = 0;
            for r in ranges {
                let (s, n) = (r.start as usize, r.count as usize);
                dst[o..o + n].copy_from_slice(&src[s..s + n]);
                o += n;
            }
        }
        Ok(out)
    }

    /// Serialise.
    ///
    /// For compressed output, frames are grouped into blocks of roughly
    /// `frames_per_block` (FPP-friendly: small first block for fast start).
    pub fn write<W: Write>(
        &self,
        w: &mut W,
        version: Version,
        compression: Compression,
        level: i32,
    ) -> Result<()> {
        if self.data.len() != self.channels as usize * self.frames as usize {
            return Err(FseqError::Arg("data length != channels*frames".into()));
        }
        match version {
            Version::V1 => {
                if compression != Compression::None || !self.sparse.is_empty() {
                    return Err(FseqError::Arg(
                        "v1 supports neither compression nor sparse ranges".into(),
                    ));
                }
                self.write_v1(w)
            }
            Version::V2 => self.write_v2(w, compression, level),
        }
    }

    pub fn to_bytes(&self, version: Version, compression: Compression) -> Result<Vec<u8>> {
        let mut v = Vec::new();
        self.write(&mut v, version, compression, 3)?;
        Ok(v)
    }

    fn var_header_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for h in &self.headers {
            let len = (h.data.len() + 4) as u16;
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&h.code);
            out.extend_from_slice(&h.data);
        }
        out
    }

    fn write_v1<W: Write>(&self, w: &mut W) -> Result<()> {
        let vh = self.var_header_bytes();
        let fixed = 28usize;
        let data_off = align4(fixed + vh.len());
        let mut h = Vec::with_capacity(data_off);
        h.extend_from_slice(b"PSEQ");
        h.extend_from_slice(&(data_off as u16).to_le_bytes());
        h.push(0); // minor
        h.push(1); // major
        h.extend_from_slice(&(fixed as u16).to_le_bytes());
        h.extend_from_slice(&self.channels.to_le_bytes());
        h.extend_from_slice(&self.frames.to_le_bytes());
        h.extend_from_slice(&(self.step_ms as u16).to_le_bytes());
        h.extend_from_slice(&0u16.to_le_bytes()); // universe count
        h.extend_from_slice(&0u16.to_le_bytes()); // universe size
        h.push(1); // gamma
        h.push(2); // colour encoding (RGB)
        h.extend_from_slice(&0u16.to_le_bytes());
        h.extend_from_slice(&vh);
        h.resize(data_off, 0);
        w.write_all(&h)?;
        w.write_all(&self.data)?;
        Ok(())
    }

    fn write_v2<W: Write>(&self, w: &mut W, compression: Compression, level: i32) -> Result<()> {
        if self.sparse.len() > 255 {
            return Err(FseqError::Arg("more than 255 sparse ranges".into()));
        }
        let frame_len = self.channels as usize;
        // Block plan: (first_frame, frame_count)
        let blocks: Vec<(u32, u32)> = if compression == Compression::None || self.frames == 0 {
            vec![]
        } else {
            plan_blocks(self.frames, frame_len)
        };
        let mut payloads: Vec<Vec<u8>> = Vec::with_capacity(blocks.len());
        for &(first, count) in &blocks {
            let s = first as usize * frame_len;
            let e = s + count as usize * frame_len;
            payloads.push(compress(compression, &self.data[s..e], level)?);
        }

        let vh = self.var_header_bytes();
        let fixed = 32usize;
        let index_len = blocks.len() * 8 + self.sparse.len() * 6;
        let header_len = fixed + index_len;
        let data_off = align4(header_len + vh.len());
        if data_off > u16::MAX as usize {
            return Err(FseqError::Arg("header too large".into()));
        }

        let mut h = Vec::with_capacity(data_off);
        h.extend_from_slice(b"PSEQ");
        h.extend_from_slice(&(data_off as u16).to_le_bytes());
        h.push(0); // minor
        h.push(2); // major
        h.extend_from_slice(&(header_len as u16).to_le_bytes());
        h.extend_from_slice(&self.channels.to_le_bytes());
        h.extend_from_slice(&self.frames.to_le_bytes());
        h.push(self.step_ms);
        h.push(0);
        h.push(compression.code());
        h.push(blocks.len() as u8);
        h.push(self.sparse.len() as u8);
        h.push(0);
        h.extend_from_slice(&self.unique_id.to_le_bytes());
        for (i, &(first, _)) in blocks.iter().enumerate() {
            h.extend_from_slice(&first.to_le_bytes());
            h.extend_from_slice(&(payloads[i].len() as u32).to_le_bytes());
        }
        for r in &self.sparse {
            h.extend_from_slice(&r.start.to_le_bytes()[..3]);
            h.extend_from_slice(&r.count.to_le_bytes()[..3]);
        }
        h.extend_from_slice(&vh);
        h.resize(data_off, 0);
        w.write_all(&h)?;
        if compression == Compression::None {
            w.write_all(&self.data)?;
        } else {
            for p in payloads {
                w.write_all(&p)?;
            }
        }
        Ok(())
    }

    pub fn read<R: Read>(r: &mut R) -> Result<Fseq> {
        let mut buf = Vec::new();
        r.read_to_end(&mut buf)?;
        Self::from_bytes(&buf)
    }

    pub fn from_bytes(b: &[u8]) -> Result<Fseq> {
        if b.len() < 28 || &b[0..4] != b"PSEQ" {
            return Err(FseqError::BadMagic);
        }
        let data_off = u16le(b, 4) as usize;
        let (minor, major) = (b[6], b[7]);
        let header_len = u16le(b, 8) as usize;
        let channels = u32le(b, 10);
        let frames = u32le(b, 14);
        let frame_len = channels as usize;
        let total = frame_len
            .checked_mul(frames as usize)
            .ok_or_else(|| FseqError::Corrupt("size overflow".into()))?;
        if data_off > b.len() {
            return Err(FseqError::Corrupt("data offset past end".into()));
        }
        match major {
            1 => {
                let step = u16le(b, 18) as u8;
                let headers = parse_var_headers(b, header_len, data_off);
                let data = b
                    .get(data_off..data_off + total)
                    .ok_or_else(|| FseqError::Corrupt("v1 data truncated".into()))?
                    .to_vec();
                Ok(Fseq {
                    step_ms: step,
                    channels,
                    frames,
                    data,
                    headers,
                    sparse: vec![],
                    unique_id: 0,
                })
            }
            2 => {
                if b.len() < 32 {
                    return Err(FseqError::Corrupt("short v2 header".into()));
                }
                let step = b[18];
                let comp = Compression::from_code(b[20] & 0x0f)?;
                // v2.1+: upper nibble extends the block count.
                let nblocks = ((b[20] as usize & 0xf0) << 4) | b[21] as usize;
                let nranges = b[22] as usize;
                let unique_id = u64::from_le_bytes(b[24..32].try_into().unwrap());
                let mut p = 32;
                let mut blocks = Vec::with_capacity(nblocks);
                for _ in 0..nblocks {
                    if p + 8 > b.len() {
                        return Err(FseqError::Corrupt("block index truncated".into()));
                    }
                    blocks.push((u32le(b, p), u32le(b, p + 4) as usize));
                    p += 8;
                }
                let mut sparse = Vec::with_capacity(nranges);
                for _ in 0..nranges {
                    if p + 6 > b.len() {
                        return Err(FseqError::Corrupt("range index truncated".into()));
                    }
                    let s = u32::from_le_bytes([b[p], b[p + 1], b[p + 2], 0]);
                    let c = u32::from_le_bytes([b[p + 3], b[p + 4], b[p + 5], 0]);
                    sparse.push(SparseRange { start: s, count: c });
                    p += 6;
                }
                let headers = parse_var_headers(b, header_len.max(p), data_off);
                let data = match comp {
                    Compression::None => b
                        .get(data_off..data_off + total)
                        .ok_or_else(|| FseqError::Corrupt("v2 data truncated".into()))?
                        .to_vec(),
                    _ => {
                        let mut out = Vec::with_capacity(total);
                        let mut off = data_off;
                        for &(_, len) in &blocks {
                            if len == 0 {
                                continue; // writers may pad the index with empty blocks
                            }
                            let chunk = b
                                .get(off..off + len)
                                .ok_or_else(|| FseqError::Corrupt("block truncated".into()))?;
                            out.extend_from_slice(&decompress(comp, chunk)?);
                            off += len;
                        }
                        if out.len() != total {
                            return Err(FseqError::Corrupt(format!(
                                "decompressed {} bytes, expected {}",
                                out.len(),
                                total
                            )));
                        }
                        out
                    }
                };
                let _ = minor;
                Ok(Fseq {
                    step_ms: step,
                    channels,
                    frames,
                    data,
                    headers,
                    sparse,
                    unique_id,
                })
            }
            _ => Err(FseqError::Version(major, minor)),
        }
    }
}

fn plan_blocks(frames: u32, frame_len: usize) -> Vec<(u32, u32)> {
    // Target ~64 KiB uncompressed per block, at most 255 blocks, with a
    // small first block so players can start quickly.
    let target = 64 * 1024usize;
    let mut per = (target / frame_len.max(1)).max(1) as u32;
    while frames.div_ceil(per) > 254 {
        per *= 2;
    }
    let mut out = Vec::new();
    let first = per.min(10).min(frames);
    out.push((0, first));
    let mut f = first;
    while f < frames {
        let n = per.min(frames - f);
        out.push((f, n));
        f += n;
    }
    out
}

fn compress(c: Compression, data: &[u8], level: i32) -> Result<Vec<u8>> {
    Ok(match c {
        Compression::None => data.to_vec(),
        Compression::Zstd => zstd::bulk::compress(data, level)?,
        Compression::Zlib => {
            let mut e = flate2::write::ZlibEncoder::new(
                Vec::new(),
                flate2::Compression::new(level.clamp(0, 9) as u32),
            );
            e.write_all(data)?;
            e.finish()?
        }
    })
}

fn decompress(c: Compression, data: &[u8]) -> Result<Vec<u8>> {
    Ok(match c {
        Compression::None => data.to_vec(),
        Compression::Zstd => {
            let mut out = Vec::new();
            zstd::stream::read::Decoder::new(data)?.read_to_end(&mut out)?;
            out
        }
        Compression::Zlib => {
            let mut out = Vec::new();
            flate2::read::ZlibDecoder::new(data).read_to_end(&mut out)?;
            out
        }
    })
}

fn parse_var_headers(b: &[u8], start: usize, end: usize) -> Vec<VarHeader> {
    let mut out = Vec::new();
    let mut p = start;
    while p + 4 <= end {
        let len = u16le(b, p) as usize;
        if len < 4 || p + len > end {
            break;
        }
        out.push(VarHeader {
            code: [b[p + 2], b[p + 3]],
            data: b[p + 4..p + len].to_vec(),
        });
        p += len;
    }
    out
}

fn align4(n: usize) -> usize {
    (n + 3) & !3
}
fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Fseq {
        let mut f = Fseq::new(300, 500, 25);
        for i in 0..f.frames {
            for (c, v) in f.frame_mut(i).iter_mut().enumerate() {
                *v = ((i as usize * 7 + c * 3) % 256) as u8;
            }
        }
        f.headers.push(VarHeader::media("song.mp3"));
        f.headers.push(VarHeader::producer("Marquee 0.1"));
        f.unique_id = 42;
        f
    }

    #[test]
    fn roundtrip_all_variants() {
        let f = sample();
        for (v, c) in [
            (Version::V1, Compression::None),
            (Version::V2, Compression::None),
            (Version::V2, Compression::Zlib),
            (Version::V2, Compression::Zstd),
        ] {
            let bytes = f.to_bytes(v, c).unwrap();
            let back = Fseq::from_bytes(&bytes).unwrap();
            assert_eq!(back.data, f.data, "{v:?} {c:?}");
            assert_eq!(back.frames, 500);
            assert_eq!(back.step_ms, 25);
            assert_eq!(back.header(b"mf").unwrap().text(), "song.mp3");
            let off = u16le(&bytes, 4) as usize;
            assert_eq!(off % 4, 0);
        }
    }

    #[test]
    fn header_layout_v2() {
        let b = sample().to_bytes(Version::V2, Compression::Zstd).unwrap();
        assert_eq!(&b[0..4], b"PSEQ");
        assert_eq!(b[7], 2);
        assert_eq!(u32le(&b, 10), 300);
        assert_eq!(u32le(&b, 14), 500);
        assert_eq!(b[18], 25);
        assert_eq!(b[20], 1);
        assert!(b[21] >= 1);
        assert_eq!(u64::from_le_bytes(b[24..32].try_into().unwrap()), 42);
    }

    #[test]
    fn sparse_ranges() {
        let f = sample();
        let s = f
            .to_sparse(&[
                SparseRange {
                    start: 10,
                    count: 6,
                },
                SparseRange {
                    start: 200,
                    count: 3,
                },
            ])
            .unwrap();
        assert_eq!(s.channels, 9);
        assert_eq!(s.frame(3)[0], f.frame(3)[10]);
        assert_eq!(s.frame(3)[6], f.frame(3)[200]);
        let back = Fseq::from_bytes(&s.to_bytes(Version::V2, Compression::Zstd).unwrap()).unwrap();
        assert_eq!(back.sparse, s.sparse);
        assert_eq!(back.data, s.data);
        assert!(s.to_bytes(Version::V1, Compression::None).is_err());
        assert!(f
            .to_sparse(&[SparseRange {
                start: 299,
                count: 2
            }])
            .is_err());
    }

    #[test]
    fn rejects_garbage() {
        assert!(matches!(
            Fseq::from_bytes(b"nope"),
            Err(FseqError::BadMagic)
        ));
        let mut b = sample().to_bytes(Version::V2, Compression::None).unwrap();
        b.truncate(100);
        assert!(Fseq::from_bytes(&b).is_err());
    }
}
