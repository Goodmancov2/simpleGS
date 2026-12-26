//! The pictures in the library. They are made once per file, one file at a time, by a second copy of this app without a
//! window: so all its memory is free again afterwards, and a broken file can't harm this one.
use crate::{App, base::*};
use egui::{ColorImage, TextureHandle, TextureOptions};
use image::RgbImage;
use std::{collections::{HashMap, VecDeque}, path::{Path, PathBuf}, sync::Arc};

/// How many pictures make one turn, how they lie in their file (a graphics card takes no picture as tall as all of them), and the size of a cover. The turning ones are half as wide.
pub const TURNS: usize = 48;
const SIZE: (u32, u32) = (1200, 750);

#[derive(Default)]
pub struct Cover { pub picture: Option<TextureHandle>, pub splats: Option<u64>, pub failed: bool, seen: u64 }
/// The cover that is going round under the pointer.
pub struct Turn { pub file: PathBuf, frames: Vec<Arc<ColorImage>>, tex: Option<TextureHandle>, shown: usize, pub from: Option<f32>, pub angle: f32 }
#[derive(Default)]
pub struct Covers { all: HashMap<PathBuf, Cover>, queue: VecDeque<PathBuf>, busy: bool, frame: u64, pub turn: Option<Turn> }

fn base(f: &Path) -> PathBuf {
    use sha2::{Digest, Sha256};
    let v = std::fs::metadata(f).ok();
    let t = v.as_ref().and_then(|v| v.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis());
    let h = Sha256::digest(format!("{}|{}|{t}", f.display(), v.map_or(0, |v| v.len())).as_bytes());
    local_folder().join("Covers").join(hex(&h[..10]))
}
fn with(b: &Path, end: &str) -> PathBuf { let mut s = b.as_os_str().to_owned(); s.push(end); s.into() }
fn color(i: &RgbImage) -> ColorImage { ColorImage::from_rgb([i.width() as usize, i.height() as usize], i) }
/// The kept picture, no bigger than it is ever shown.
fn small(b: &Path) -> Option<ColorImage> { let i = image::open(with(b, ".jpg")).ok()?.to_rgb8(); Some(color(&image::imageops::thumbnail(&i, SIZE.0 * 3 / 4, SIZE.1 * 3 / 4))) }
fn number(b: &Path) -> Option<u64> { std::fs::read_to_string(with(b, ".txt")).ok()?.trim().parse().ok() }

fn jpeg(i: &RgbImage, to: &Path, quality: u8) -> bool {
    let mut b = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut b, quality).encode_image(i).is_ok() && write(to, &b).is_ok()
}
/// In the copy without a window: writes B.jpg and says so, then B.turn.jpg and B.txt.
pub fn make(file: &Path, b: &Path) -> i32 {
    let mut first = true;
    let mut strip = vec![];
    let n = splat_engine::cover(file, SIZE, TURNS as u32, |p, w, h| {
        if first { first = false; if let Some(i) = RgbImage::from_raw(w, h, p.to_vec()) { jpeg(&i, &with(b, ".jpg"), 85); } println!("cover"); } else { strip.extend_from_slice(p); }
    });
    if n == 0 { return 1; }
    if let Some(i) = RgbImage::from_raw(SIZE.0 / 2, SIZE.1 / 2 * TURNS as u32, strip) { jpeg(&i, &with(b, ".turn.jpg"), 72); }
    if write(&with(b, ".txt"), n.to_string().as_bytes()).is_ok() { 0 } else { 1 }
}

impl Covers {
    pub fn get(&mut self, f: &Path) -> Option<&Cover> { let n = self.frame; self.all.get_mut(f).map(|c| { c.seen = n; &*c }) }
    /// Once per drawing of the library: lets go of pictures that have been out of sight.
    pub fn tick(&mut self) {
        self.frame += 1;
        if self.all.len() > 80 && self.frame % 60 == 0 { let old = self.frame - 60; let q = &self.queue; self.all.retain(|f, c| c.seen >= old || q.contains(f) || c.picture.is_none()); }
    }
    /// The file itself is a different one now.
    pub fn changed(&mut self, f: &Path) { self.all.remove(f); }
}
impl App {
    pub fn want_cover(&mut self, f: &Path) {
        if self.covers.all.contains_key(f) { return; }
        self.covers.all.insert(f.into(), Cover { seen: self.covers.frame, ..Default::default() });
        let (f, g) = (f.to_path_buf(), f.to_path_buf());
        self.post.after(move || { let b = base(&f); number(&b).and_then(|n| Some((small(&b)?, n))) }, move |a, c, r| {
            if let Some((i, n)) = r { if let Some(v) = a.covers.all.get_mut(&g) { v.picture = Some(c.load_texture("cover", i, TextureOptions::LINEAR)); v.splats = Some(n); } }
            else { a.covers.queue.push_back(g); a.next_cover(); }
        });
    }
    /// After the opening view was changed. The old picture stays until the new one is there.
    pub fn remake_cover(&mut self, f: &Path) {
        let _ = std::fs::remove_file(with(&base(f), ".txt"));
        self.covers.all.entry(f.into()).or_default();
        if !self.covers.queue.iter().any(|q| q == f) { self.covers.queue.push_back(f.into()); }
        self.next_cover();
    }
    /// The name of the kept pictures follows from the file's path. `old` is what it was before the file was renamed.
    pub fn cover_base(f: &Path) -> PathBuf { base(f) }
    pub fn cover_renamed(&mut self, from: &Path, old: &Path, to: &Path) {
        let new = base(to);
        for e in [".jpg", ".turn.jpg", ".txt"] { let _ = std::fs::rename(with(old, e), with(&new, e)); }
        if let Some(c) = self.covers.all.remove(from) { self.covers.all.insert(to.into(), c); }
    }
    pub fn next_cover(&mut self) {
        // not while a splat is open: both would need the graphics card and a lot of memory
        if self.covers.busy || self.stage.file.is_some() { return; }
        let Some(f) = self.covers.queue.pop_front() else { return };
        self.covers.busy = true;
        let post = self.post.clone();
        std::thread::spawn(move || {
            let b = base(&f);
            let run = || -> std::io::Result<bool> {
                use std::io::BufRead;
                let mut c = quiet(std::env::current_exe()?);
                #[cfg(windows)]
                { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000 | 0x4000); } // no window, and after everything else
                let mut p = c.arg("--cover").arg(&f).arg(&b).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn()?;
                for l in std::io::BufReader::new(p.stdout.take().unwrap()).lines() {
                    if l?.trim() == "cover" && let Some(i) = small(&b) { let f = f.clone(); post.tell(move |a, c| if let Some(v) = a.covers.all.get_mut(&f) { v.picture = Some(c.load_texture("cover", i, TextureOptions::LINEAR)); }); }
                }
                Ok(p.wait()?.success())
            };
            let good = run().unwrap_or(false);
            let n = number(&b);
            post.tell(move |a, _| {
                a.covers.busy = false;
                if let Some(v) = a.covers.all.get_mut(&f) { if good { v.splats = n; } else { v.failed = true; } }
                a.next_cover();
            });
        });
    }

    /// The pointer is over this cover, at `x` from 0 to 1 across it.
    pub fn turn_cover(&mut self, f: &Path, x: f32) {
        if self.covers.turn.as_ref().is_none_or(|t| t.file != f) {
            if self.covers.all.get(f).is_none_or(|c| c.splats.is_none()) { return; }
            self.covers.turn = Some(Turn { file: f.into(), frames: vec![], tex: None, shown: 0, from: None, angle: 0.0 });
            let (f, g) = (f.to_path_buf(), f.to_path_buf());
            self.post.after(move || {
                let Ok(i) = image::open(with(&base(&f), ".turn.jpg")) else { return vec![] };
                let (i, h) = (i.to_rgb8(), SIZE.1 / 2);
                if i.height() != h * TURNS as u32 { return vec![]; }
                let row = (i.width() * h * 3) as usize;
                (0..TURNS).map(|k| Arc::new(ColorImage::from_rgb([i.width() as usize, h as usize], &i.as_raw()[k * row..(k + 1) * row]))).collect()
            }, move |a, _, v| if let Some(t) = &mut a.covers.turn && t.file == g { t.frames = v; });
        }
        let t = self.covers.turn.as_mut().unwrap();
        let from = *t.from.get_or_insert(x - t.angle / TURNS as f32);
        t.angle = (x - from) * TURNS as f32;
    }
    /// It goes back to where it stood when the pointer leaves.
    pub fn settle_cover(&mut self, ctx: &egui::Context) {
        let Some(t) = &mut self.covers.turn else { return };
        t.from = None;
        t.angle *= (-ctx.input(|i| i.stable_dt).min(0.05) * 14.0).exp();
        if t.angle.abs() < 0.5 { self.covers.turn = None; }
        ctx.request_repaint();
    }
    /// The picture to show over the cover, while it is turned.
    pub fn turned(&mut self, f: &Path, ctx: &egui::Context) -> Option<egui::TextureId> {
        let t = self.covers.turn.as_mut().filter(|t| t.file == f && !t.frames.is_empty())?;
        let step = (t.angle.round() as i32).rem_euclid(TURNS as i32) as usize;
        if step == 0 { return None; }
        let i = t.frames[step].clone();
        match &mut t.tex { Some(x) => if t.shown != step { x.set(i, TextureOptions::LINEAR) }, None => t.tex = Some(ctx.load_texture("turn", i, TextureOptions::LINEAR)) }
        t.shown = step;
        t.tex.as_ref().map(|t| t.id())
    }
}
