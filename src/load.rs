//! Reading splats: .ply (3DGS), .spz (versions 1 to 3), .splat, and .splatscene (a zip of those plus scene.json).
use glam::{Quat, Vec3};
use rayon::prelude::*;
use std::{io::Read, path::Path};

/// One splat in 32 bytes, as the graphics card reads it.
#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Splat {
    pub at: [f32; 3],
    /// size x y (half floats)
    size: u32,
    /// size z + opacity, red + green, blue + turn x, turn y + z
    rest: [u32; 4],
}

/// 15 colour-by-direction terms for three colours, a byte each, padded to 48.
pub type Sheen = [u8; 48];

#[derive(Default)]
pub struct Cloud {
    pub splats: Vec<Splat>,
    /// Empty when no part has any.
    pub sheen: Vec<Sheen>,
    /// Contents of scene.json, when the file had one.
    pub info: serde_json::Value,
}

fn half(v: f32) -> u32 {
    let b = v.to_bits();
    let s = b >> 16 & 0x8000;
    let e = (b >> 23 & 255) as i32 - 112;
    if e >= 31 { s | 0x7bff } else if e <= 0 { s | ((v.abs() * 16_777_216.0 + 0.5) as u32).min(1023) } else { s | (e as u32) << 10 | (b >> 13 & 1023) }
}
pub fn unhalf(h: u32) -> f32 {
    let (s, e, m) = (h >> 15 & 1, h >> 10 & 31, h & 1023);
    let v = if e == 0 { m as f32 / 16_777_216.0 } else { f32::from_bits((e + 112) << 23 | m << 13) };
    if s == 1 { -v } else { v }
}
fn snorm(v: f32) -> u32 { ((v.clamp(-1.0, 1.0) * 32767.0).round() as i16 as u16) as u32 }

impl Splat {
    fn new(at: Vec3, size: Vec3, turn: Quat, colour: [f32; 3], opacity: f32) -> Splat {
        let q = if turn.length_squared() > 1e-12 && turn.is_finite() { turn.normalize() } else { Quat::IDENTITY };
        let q = if q.w < 0.0 { -q } else { q };
        let sound = at.is_finite() && size.is_finite() && opacity.is_finite() && colour.iter().all(|c| c.is_finite());
        Splat {
            at: if sound { at.into() } else { [0.0; 3] },
            size: half(size.x) | half(size.y) << 16,
            rest: [half(size.z) | half(if sound { opacity } else { 0.0 }) << 16, half(colour[0]) | half(colour[1]) << 16, half(colour[2]) | snorm(q.x) << 16, snorm(q.y) | snorm(q.z) << 16],
        }
    }
    pub fn opacity(&self) -> f32 { unhalf(self.rest[0] >> 16) }
    pub fn reach(&self) -> f32 { 3.0 * unhalf(self.size & 0xffff).max(unhalf(self.size >> 16)).max(unhalf(self.rest[0] & 0xffff)) }
}

const FLAT: f32 = 0.282_094_79;
type Res<T> = Result<T, String>;

pub fn open(path: &Path) -> Res<Cloud> {
    let file = std::fs::File::open(path).map_err(|e| format!("Can't open {}: {e}", path.display()))?;
    // The file is only read, and a scan is not rewritten while it is being looked at.
    let bytes = unsafe { memmap2::Mmap::map(&file) }.map_err(|e| e.to_string())?;
    read(&bytes, &path.file_name().unwrap_or_default().to_string_lossy())
}

fn read(b: &[u8], name: &str) -> Res<Cloud> {
    if b.starts_with(b"ply") { ply(b) }
    else if b.starts_with(&[0x1f, 0x8b]) { spz(b) }
    else if b.starts_with(b"PK\x03\x04") { scene(b) }
    else if name.to_lowercase().ends_with(".splat") && b.len() % 32 == 0 { dot_splat(b) }
    else { Err(format!("{name} is not a splat file this app can read (.splatscene, .ply, .spz or .splat)")) }
}

fn f32_at(b: &[u8], i: usize) -> f32 { f32::from_le_bytes(b[i..i + 4].try_into().unwrap()) }
fn u32_at(b: &[u8], i: usize) -> usize { u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as usize }
fn u16_at(b: &[u8], i: usize) -> usize { u16::from_le_bytes(b[i..i + 2].try_into().unwrap()) as usize }

fn ply(b: &[u8]) -> Res<Cloud> {
    let end = b.windows(11).take(65_536).position(|w| w == b"end_header\n").ok_or("This .ply has no readable header")?;
    let head = String::from_utf8_lossy(&b[..end]);
    if !head.contains("binary_little_endian") { return Err("Only binary .ply splats can be read, not text ones".into()); }
    let (mut n, mut stride, mut at, mut vertex) = (0usize, 0usize, std::collections::HashMap::new(), false);
    let mut info = serde_json::Value::Null;
    for l in head.lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        // where to stand at first, as noted by the maker
        if let Some(v) = l.strip_prefix("comment view ").and_then(|v| serde_json::from_str::<serde_json::Value>(v).ok()) { info = serde_json::json!({ "view": v }); }
        match w[..] {
            ["element", "vertex", k] => { vertex = true; n = k.parse().map_err(|_| "Bad .ply header")?; }
            ["element", ..] => { if !vertex { return Err("This .ply is packed in a way this app can't read; export it as a normal .ply".into()); } vertex = false; }
            ["property", kind, name] if vertex => {
                if matches!(kind, "float" | "float32") { at.insert(name.to_string(), stride); }
                stride += match kind { "float" | "float32" | "int" | "uint" | "int32" | "uint32" => 4, "double" | "float64" => 8, "short" | "ushort" | "int16" | "uint16" => 2, _ => 1 };
            }
            _ => {}
        }
    }
    let get = |k: &str| at.get(k).copied().ok_or(format!("This .ply is not a Gaussian splat (it has no \"{k}\")"));
    let (x, s, q, c, o) = ([get("x")?, get("y")?, get("z")?], [get("scale_0")?, get("scale_1")?, get("scale_2")?], [get("rot_0")?, get("rot_1")?, get("rot_2")?, get("rot_3")?], [get("f_dc_0")?, get("f_dc_1")?, get("f_dc_2")?], get("opacity")?);
    let body = &b[end + 11..];
    if body.len() < n * stride { return Err("This .ply is cut short: part of the file is missing".into()); }
    let terms = (0..45).take_while(|i| at.contains_key(&format!("f_rest_{i}"))).count() / 3;
    let sh: Vec<[usize; 3]> = (0..terms).map(|j| std::array::from_fn(|k| at[&format!("f_rest_{}", k * terms + j)])).collect();
    let rec = |i: usize| &body[i * stride..(i + 1) * stride];
    let splats = (0..n).into_par_iter().map(|i| {
        let r = rec(i);
        Splat::new(Vec3::from(x.map(|k| f32_at(r, k))), Vec3::from(s.map(|k| f32_at(r, k).exp())), Quat::from_xyzw(f32_at(r, q[1]), f32_at(r, q[2]), f32_at(r, q[3]), f32_at(r, q[0])), c.map(|k| 0.5 + FLAT * f32_at(r, k)), 1.0 / (1.0 + (-f32_at(r, o)).exp()))
    }).collect();
    let sheen = if terms == 0 { vec![] } else {
        (0..n).into_par_iter().map(|i| { let r = rec(i); let mut v = [0u8; 48]; for (j, t) in sh.iter().enumerate() { for k in 0..3 { v[j * 3 + k] = (f32_at(r, t[k]).clamp(-1.0, 1.0) * 127.0).round() as i8 as u8; } } v }).collect()
    };
    Ok(Cloud { splats, sheen, info })
}

fn spz(b: &[u8]) -> Res<Cloud> {
    let mut d = Vec::with_capacity(b.len() * 3);
    flate2::read::MultiGzDecoder::new(b).read_to_end(&mut d).map_err(|e| format!("This .spz is damaged: {e}"))?;
    if d.len() < 16 || &d[..4] != b"NGSP" { return Err("This .spz has no readable header".into()); }
    let (version, n, degree, bits) = (u32_at(&d, 4), u32_at(&d, 8), d[12] as usize, d[13]);
    if !(2..=3).contains(&version) || degree > 3 { return Err(format!(".spz version {version} is not supported yet")); }
    let terms = (degree + 1) * (degree + 1) - 1;
    let turn = if version == 3 { 4 } else { 3 };
    if d.len() < 16 + n * (9 + 1 + 3 + 3 + turn + terms * 3) { return Err("This .spz is cut short".into()); }
    let (mut from, unit) = (16, 1.0 / (1u32 << bits) as f32);
    let mut take = |w: usize| { let s = &d[from..from + n * w]; from += n * w; s };
    let (p, a, c, s, r, h) = (take(9), take(1), take(3), take(3), take(turn), take(terms * 3));
    let splats = (0..n).into_par_iter().map(|i| {
        let at = Vec3::from(std::array::from_fn(|k| { let o = i * 9 + k * 3; ((p[o] as i32) << 8 | (p[o + 1] as i32) << 16 | (p[o + 2] as i32) << 24) as f32 / 256.0 * unit }));
        let q = if version == 3 {
            let mut v = u32_at(r, i * 4) as u32;
            let big = (v >> 30) as usize;
            let (mut q, mut sum) = ([0f32; 4], 0.0);
            for k in (0..4).rev() { if k != big { let m = std::f32::consts::FRAC_1_SQRT_2 * (v & 511) as f32 / 511.0; q[k] = if v >> 9 & 1 == 1 { -m } else { m }; sum += m * m; v >>= 10; } }
            q[big] = (1.0f32 - sum).max(0.0).sqrt();
            Quat::from_array(q)
        } else {
            let v = Vec3::from(std::array::from_fn(|k| r[i * 3 + k] as f32 / 127.5 - 1.0));
            Quat::from_xyzw(v.x, v.y, v.z, (1.0 - v.length_squared()).max(0.0).sqrt())
        };
        Splat::new(at, Vec3::from(std::array::from_fn(|k| (s[i * 3 + k] as f32 / 16.0 - 10.0).exp())), q, std::array::from_fn(|k| 0.5 + FLAT * (c[i * 3 + k] as f32 / 255.0 - 0.5) / 0.15), a[i] as f32 / 255.0)
    }).collect();
    let sheen = if terms == 0 { vec![] } else {
        (0..n).into_par_iter().map(|i| { let mut v = [0u8; 48]; for k in 0..terms * 3 { v[k] = ((h[i * terms * 3 + k] as f32 - 128.0) / 128.0 * 127.0).round() as i8 as u8; } v }).collect()
    };
    Ok(Cloud { splats, sheen, ..Default::default() })
}

fn dot_splat(b: &[u8]) -> Res<Cloud> {
    let splats = b.par_chunks_exact(32).map(|r| {
        let v = |i: usize| Vec3::new(f32_at(r, i), f32_at(r, i + 4), f32_at(r, i + 8));
        let q = |i: usize| (r[28 + i] as f32 - 128.0) / 128.0;
        Splat::new(v(0), v(12), Quat::from_xyzw(q(1), q(2), q(3), q(0)), std::array::from_fn(|k| r[24 + k] as f32 / 255.0), r[27] as f32 / 255.0)
    }).collect();
    Ok(Cloud { splats, ..Default::default() })
}

/// Files inside a zip: name and contents (stored or deflated).
fn unzip(b: &[u8]) -> Res<Vec<(String, std::borrow::Cow<'_, [u8]>)>> {
    let bad = || "This .splatscene is damaged".to_string();
    let tail = b.len().saturating_sub(66_000);
    let e = tail + b[tail..].windows(4).rposition(|w| w == b"PK\x05\x06").ok_or_else(bad)?;
    if b.len() < e + 22 { return Err(bad()); }
    let (count, mut p) = (u16_at(b, e + 10), u32_at(b, e + 16));
    let mut out = vec![];
    for _ in 0..count {
        if b.get(p..p + 4) != Some(b"PK\x01\x02") || b.len() < p + 46 { return Err(bad()); }
        let (how, size, full, name, extra, note, at) = (u16_at(b, p + 10), u32_at(b, p + 20), u32_at(b, p + 24), u16_at(b, p + 28), u16_at(b, p + 30), u16_at(b, p + 32), u32_at(b, p + 42));
        let title = String::from_utf8_lossy(b.get(p + 46..p + 46 + name).ok_or_else(bad)?).into_owned();
        if b.len() < at + 30 { return Err(bad()); }
        let start = at + 30 + u16_at(b, at + 26) + u16_at(b, at + 28);
        let raw = b.get(start..start + size).ok_or_else(bad)?;
        out.push((title, match how {
            0 => raw.into(),
            8 => { let mut v = Vec::with_capacity(full); flate2::read::DeflateDecoder::new(raw).read_to_end(&mut v).map_err(|_| bad())?; v.into() }
            _ => return Err("This .splatscene is zipped in a way this app can't read".into()),
        }));
        p += 46 + name + extra + note;
    }
    Ok(out)
}

/// A zip of splats. scene.json says where each part goes: {"parts": [{"file": …, "at": [x, y, z]}], "view": {…}}.
/// Without one, every splat file in the zip is shown where it is.
fn scene(b: &[u8]) -> Res<Cloud> {
    let files = unzip(b)?;
    let find = |n: &str| files.iter().find(|f| f.0 == n);
    let info: serde_json::Value = match find("scene.json") { Some(f) => serde_json::from_slice(&f.1).map_err(|e| format!("scene.json: {e}"))?, None => Default::default() };
    let parts: Vec<(String, Vec3)> = match info["parts"].as_array() {
        Some(a) => a.iter().map(|p| (p["file"].as_str().unwrap_or("").to_string(), Vec3::from(std::array::from_fn(|k| p["at"][k].as_f64().unwrap_or(0.0) as f32)))).collect(),
        None => files.iter().filter(|f| !f.0.contains("__MACOSX") && [".ply", ".spz", ".splat"].iter().any(|e| f.0.to_lowercase().ends_with(e))).map(|f| (f.0.clone(), Vec3::ZERO)).collect(),
    };
    if parts.is_empty() { return Err("There are no splats in this file".into()); }
    let clouds: Vec<Cloud> = parts.par_iter().map(|(name, by)| {
        let f = find(name).ok_or(format!("{name} is missing from this file"))?;
        let mut c = read(&f.1, name)?;
        if *by != Vec3::ZERO { c.splats.par_iter_mut().for_each(|s| s.at = (Vec3::from(s.at) + *by).into()); }
        Ok(c)
    }).collect::<Res<_>>()?;
    let any = clouds.iter().any(|c| !c.sheen.is_empty());
    let mut all = Cloud { info, ..Default::default() };
    for mut c in clouds { if any { c.sheen.resize(c.splats.len(), [0; 48]); all.sheen.append(&mut c.sheen); } if all.splats.is_empty() { all.splats = c.splats } else { all.splats.append(&mut c.splats) } }
    Ok(all)
}

/// Where the splats should go in memory: near each other in space, near each other in memory. Leaves out unseen ones.
pub fn tidy(c: &Cloud) -> Vec<u32> {
    let mut keep: Vec<u32> = (0..c.splats.len() as u32).into_par_iter().filter(|&i| c.splats[i as usize].opacity() > 0.004).collect();
    let step = (keep.len() / 20_000).max(1);
    let (mut lo, mut hi) = (Vec3::ZERO, Vec3::ZERO);
    for k in 0..3 { let mut v: Vec<f32> = keep.iter().step_by(step).map(|&i| c.splats[i as usize].at[k]).collect(); v.sort_by(f32::total_cmp); if let (Some(a), Some(b)) = (v.get(v.len() / 200), v.get(v.len() * 199 / 200)) { lo[k] = *a; hi[k] = *b; } }
    let scale = 1023.0 / (hi - lo).max(Vec3::splat(1e-6));
    let spread = |v: f32| { let mut x = v.clamp(0.0, 1023.0) as u32; x = (x | x << 16) & 0x30000ff; x = (x | x << 8) & 0x300f00f; x = (x | x << 4) & 0x30c30c3; (x | x << 2) & 0x9249249 };
    keep.par_sort_by_cached_key(|&i| { let q = (Vec3::from(c.splats[i as usize].at) - lo) * scale; spread(q.x) | spread(q.y) << 1 | spread(q.z) << 2 });
    keep
}
