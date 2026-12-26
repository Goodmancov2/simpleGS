//! The engine of Splat Viewer: reads, sorts and draws splats. The Mac app is Swift (app/) and talks to it through the
//! calls in app/engine.h. The Windows app is Rust (windows/) and uses `Live`.
mod camera;
pub mod gpu;
mod load;
pub mod lut;
#[cfg(target_os = "macos")]
mod mac;
mod order;

use camera::Camera;
use glam::Vec3;
use gpu::{Gpu, How, Painter, Scene, Studio};
use order::{Look, Sorter};
use rayon::prelude::*;
use std::{path::{Path, PathBuf}, sync::{Arc, mpsc}, time::Instant};

/// What to do with a finished picture: its pixels (RGB), width and height.
pub type PictureDone = Box<dyn FnOnce(&[u8], u32, u32) + Send>;
type Opened = Box<(Scene, Camera, f32)>;

/// Something the engine finished by itself.
enum News { Loaded(PathBuf, Result<Opened, String>), Sorted(u32, Look, Vec<u32>) }
pub enum Cmd {
    Open(PathBuf), Close,
    Size(u32, u32), Wake, Orbit(f32, f32), Slide(f32, f32), Zoom(f32), Focus(f32, f32), Walk(Vec3),
    Light(f32), Lens(f32), Look(Option<Box<lut::Lut>>), HowMuch(f32), NextUp, Home, Keep, Sharp(bool), Picture(u32, PictureDone),
}
type Job = (u32, Arc<Vec<[f32; 4]>>, Look);

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Default)]
pub struct State { pub phase: i32, pub drawn: bool, pub home: bool, pub splats: u64, pub light: f32, pub lens: f32 }
pub const EMPTY: i32 = 0;
pub const OPENING: i32 = 1;
pub const READY: i32 = 2;
pub const FAILED: i32 = 3;

const BACK: f32 = 0.067;
const BEST: How = How { f: 0.0, share: 1.0, finest: 400.0, light: 1.0, look: 0.0, back: BACK, solid: 0.992, skip: false };
const QUICK: How = How { finest: 100.0, solid: 0.95, skip: true, ..BEST };

// ---- opening views kept between visits

fn notes_path() -> Option<PathBuf> {
    let (home, folder) = if cfg!(windows) { ("APPDATA", "Splat Viewer/views.json") } else { ("HOME", "Library/Application Support/Splat Viewer/views.json") };
    Some(PathBuf::from(std::env::var_os(home)?).join(folder))
}
fn notes() -> serde_json::Value { notes_path().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| serde_json::json!({})) }
fn note(f: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>)) {
    let mut n = notes();
    if !n["views"].is_object() { n = serde_json::json!({"views": {}}); }
    f(n["views"].as_object_mut().unwrap());
    if let Some(p) = notes_path() { let _ = std::fs::create_dir_all(p.parent().unwrap()); let _ = std::fs::write(p, serde_json::to_vec_pretty(&n).unwrap()); }
}
/// The opening view: the one kept here, else the file's own, else a guess. The light, if not given, follows how dark the scene is.
fn opening(g: &Gpu, s: &Scene, file: &Path) -> (Camera, f32) {
    let (c, light) = Camera::read(&notes()["views"][file.to_string_lossy().as_ref()]).or_else(|| Camera::read(&s.info["view"])).unwrap_or_else(|| (Camera::guess(&s.at), None));
    let light = light.unwrap_or_else(|| {
        let p = shoot(g, s, &mut Studio::new(g, s, (320, 200)), &mut Sorter::default(), &c, (1.0, 0.0), (320, 200));
        let mut m: Vec<u8> = p.chunks(3).map(|c| (c[0] as u32 * 54 + c[1] as u32 * 183 + c[2] as u32 * 19 >> 8) as u8).collect();
        m.sort();
        (80.0 / (m[m.len() / 2] as f32).max(1.0)).clamp(1.0, 1.7)
    });
    (c, light)
}
fn shoot(g: &Gpu, s: &Scene, studio: &mut Studio, sorter: &mut Sorter, c: &Camera, (light, look): (f32, f32), (w, h): (u32, u32)) -> Vec<u8> {
    let l = c.look(w as f32, h as f32);
    let v = sorter.sort(&s.at, &l);
    s.set_order(g, &v);
    studio.shoot(g, s, v.len() as u32, &l, &How { f: c.lens(w as f32, h as f32), light, look, ..BEST })
}

/// One picture to come: where from, how, whether another should follow at once, and whether it is as good as it gets.
struct Next { look: Look, how: How, moving: bool, done: bool }

/// The splat that is open and how it is looked at. Whoever owns it says what to do (`hear`), and gives it something to draw on.
pub struct Live {
    gpu: Gpu, size: (u32, u32), painter: Painter, tell: Arc<dyn Fn(News) + Send + Sync>, news: mpsc::Receiver<News>,
    scene: Option<Scene>, file: Option<PathBuf>, loading: bool, waiting: Option<PathBuf>, closed: bool, phase: i32, trouble: String, drawn: bool,
    now: Camera, goal: Camera, home: Camera, light: f32, light_goal: f32, home_light: f32, walk: Vec3, cube: Option<wgpu::TextureView>, how_much: f32,
    jobs: mpsc::Sender<Job>, turn_no: u32, asked: Option<Look>, sorted: Option<Look>, count: u32,
    last: Instant, gap: f32, share: f32, always_best: bool, /// there is something new to draw
    need: bool,
}

impl Live {
    /// `wake` is called, on any thread, when there is something new and `draw` should be called again.
    pub fn new(gpu: Gpu, format: wgpu::TextureFormat, size: (u32, u32), wake: impl Fn() + Send + Sync + 'static) -> Live {
        let painter = Painter::new(&gpu, format, size);
        let ((line, news), (jobs, todo)) = (mpsc::channel(), mpsc::channel::<Job>());
        let tell: Arc<dyn Fn(News) + Send + Sync> = Arc::new(move |n| { let _ = line.send(n); wake(); });
        let back = tell.clone();
        std::thread::spawn(move || { let mut s = Sorter::default(); while let Ok(mut j) = todo.recv() { while let Ok(newer) = todo.try_recv() { j = newer; } let v = s.sort(&j.1, &j.2); back(News::Sorted(j.0, j.2, v)); } });
        let c = Camera::guess(&[]);
        Live { gpu, size, painter, tell, news, scene: None, file: None, loading: false, waiting: None, closed: false, phase: EMPTY, trouble: String::new(), drawn: false, now: c, goal: c, home: c, light: 1.0, light_goal: 1.0, home_light: 1.0, walk: Vec3::ZERO, cube: None, how_much: 1.0, jobs, turn_no: 0, asked: None, sorted: None, count: 0, last: Instant::now(), gap: 0.03, share: 0.75, always_best: false, need: true }
    }
    fn size(&self) -> (f32, f32) { (self.size.0 as f32, self.size.1 as f32) }
    fn look(&self) -> f32 { if self.cube.is_some() { self.how_much } else { 0.0 } }
    fn let_go(&mut self) {
        self.scene = None; self.count = 0; self.sorted = None; self.asked = None; self.turn_no += 1; self.drawn = false; self.walk = Vec3::ZERO; self.file = None;
        self.painter.clear_scene();
        // the memory is only free once the last picture is finished with it
        let _ = self.gpu.dev.poll(wgpu::PollType::wait_indefinitely());
    }
    fn open(&mut self, file: PathBuf) {
        self.closed = false; self.phase = OPENING; self.need = true;
        // let go of the old scene first: two big ones may not fit in memory
        self.let_go();
        if self.loading { self.waiting = Some(file); return; }
        self.loading = true;
        let (g, tell) = (self.gpu.clone(), self.tell.clone());
        std::thread::spawn(move || {
            let r = load::open(&file).and_then(|c| if c.splats.is_empty() { Err("There are no splats in this file.".into()) } else {
                let s = Scene::new(&g, c);
                let (c, light) = opening(&g, &s, &file);
                Ok(Box::new((s, c, light)))
            });
            tell(News::Loaded(file, r));
        });
    }
    /// The solid thing at this place in the picture.
    fn spot(&self, x: f32, y: f32) -> Option<Vec3> {
        let s = self.scene.as_ref()?;
        let (w, h) = self.size();
        let (l, f) = (self.now.look(w, h), self.now.lens(w, h));
        let ray = (l.ahead + l.right * ((x - w * 0.5) / f) - l.up * ((y - h * 0.5) / f)).normalize();
        let mut hits: Vec<(f32, u8)> = s.at.par_iter().zip(s.opacity.par_iter()).filter_map(|(p, o)| { let d = Vec3::new(p[0], p[1], p[2]) - l.eye; let z = d.dot(ray); let r = (p[3] * 0.35).max(2.0 * z / f); (z > order::NEAR && (d - ray * z).length_squared() < r * r).then_some((z, *o)) }).collect();
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut left = 1.0;
        for (z, o) in hits { left *= 1.0 - o as f32 / 255.0 * 0.7; if left < 0.35 { return Some(l.eye + ray * z); } }
        None
    }
    fn catch_up(&mut self) {
        while let Ok(n) = self.news.try_recv() { self.need = true; match n {
            News::Loaded(file, r) => {
                self.loading = false;
                if let Some(next) = self.waiting.take() { drop(r); self.open(next); continue; }
                if self.closed { continue; }
                match r {
                    Ok(b) => {
                        let (s, c, light) = *b;
                        (self.now, self.goal, self.home, self.light, self.light_goal, self.home_light) = (c, c, c, light, light, light);
                        self.painter.show_scene(&self.gpu, &s);
                        self.scene = Some(s); self.asked = None; self.sorted = None; self.count = 0; self.share = 0.75; self.gap = 0.03;
                        self.file = Some(file); self.phase = READY;
                    }
                    Err(e) => { self.trouble = e; self.phase = FAILED; }
                }
            }
            News::Sorted(no, look, order) => if no == self.turn_no && let Some(s) = &self.scene { s.set_order(&self.gpu, &order); self.count = order.len() as u32; self.sorted = Some(look); },
        } }
    }
    pub fn hear(&mut self, c: Cmd) {
        let (w, h) = self.size();
        self.need = true;
        match c {
            Cmd::Open(f) => self.open(f),
            Cmd::Close => { self.let_go(); self.waiting = None; self.closed = true; self.phase = EMPTY; }
            Cmd::Size(w, h) => if (w, h) != self.size && w > 0 && h > 0 {
                self.size = (w, h);
                self.painter.resize(&self.gpu, (w, h));
                if let Some(s) = &self.scene { self.painter.show_scene(&self.gpu, s); }
            },
            Cmd::Wake => {}
            Cmd::Sharp(on) => self.always_best = on,
            Cmd::HowMuch(v) => self.how_much = v.clamp(0.0, 1.0),
            Cmd::Look(l) => { self.cube = l.map(|l| gpu::cube(&self.gpu, &l)); if let Some(c) = &self.cube { self.painter.set_cube(&self.gpu, c.clone()); } }
            _ if self.scene.is_none() => {}
            Cmd::Orbit(dx, dy) => { self.goal.turn += dx / h * 3.2; self.goal.tilt = (self.goal.tilt + dy / h * 3.2).clamp(-1.5, 1.5); }
            Cmd::Slide(dx, dy) => { let k = self.goal.away / self.goal.lens(w, h); self.goal.slide(-dx * k, dy * k, 0.0, w, h); }
            Cmd::Zoom(by) => self.goal.away = (self.goal.away * by.exp()).clamp(self.home.away * 0.02, self.home.away * 20.0),
            Cmd::Focus(x, y) => if let Some(p) = self.spot(x, y) { self.goal.middle = p; },
            Cmd::Walk(v) => self.walk = v,
            Cmd::Light(v) => self.light_goal = v.clamp(0.2, 4.0),
            Cmd::Lens(mm) => self.goal.mm = mm.clamp(12.0, 300.0),
            Cmd::NextUp => { self.goal.up = (self.goal.up + 1) % 6; self.now.up = self.goal.up; }
            Cmd::Home => {
                let whole = ((self.goal.turn - self.home.turn) / std::f32::consts::TAU).round() * std::f32::consts::TAU;
                self.goal = Camera { turn: self.home.turn + whole, ..self.home }; self.now.up = self.home.up; self.light_goal = self.home_light;
            }
            Cmd::Keep => if let Some(f) = &self.file {
                let (k, v) = (f.to_string_lossy().into_owned(), self.goal.save(self.light_goal));
                note(|n| { n.insert(k, v); });
                (self.home, self.home_light) = (self.goal, self.light_goal);
            },
            Cmd::Picture(wide, done) => {
                let k = (wide as f32 / w).max(1.0);
                let size = ((w * k) as u32, (h * k) as u32);
                let s = self.scene.as_ref().unwrap();
                let mut studio = Studio::new(&self.gpu, s, size);
                if let Some(c) = &self.cube { studio.painter.set_cube(&self.gpu, c.clone()); }
                let p = shoot(&self.gpu, s, &mut studio, &mut Sorter::default(), &self.now, (self.light, self.look()), size);
                self.asked = None; self.sorted = None; self.turn_no += 1;
                done(&p, size.0, size.1);
            }
        }
    }
    /// Moves on to the next picture. None: there is nothing to show yet.
    fn next(&mut self) -> Option<Next> {
        let t = Instant::now();
        let gap = t.duration_since(self.last).as_secs_f32();
        self.last = t;
        let step = gap.min(0.05);
        let (w, h) = self.size();
        if self.walk != Vec3::ZERO { let go = self.walk * self.goal.away * 0.6 * step; self.goal.slide(go.x, go.y, go.z, w, h); }
        let moving = self.now != self.goal || self.walk != Vec3::ZERO || self.light != self.light_goal;
        let ease = 1.0 - (-step * 16.0).exp();
        self.now = self.now.towards(&self.goal, ease);
        self.light += (self.light_goal - self.light) * ease;
        if (self.light - self.light_goal).abs() < 0.002 { self.light = self.light_goal; }
        let look = self.now.look(w, h);
        if let Some(s) = &self.scene && self.asked != Some(look) { let _ = self.jobs.send((self.turn_no, s.at.clone(), look)); self.asked = Some(look); }
        // Keep to about 30 pictures a second by drawing fewer pixels while moving, never fewer than half each way.
        if moving && gap < 0.25 { self.gap += (gap - self.gap) * 0.2; if self.gap > 0.036 { self.share = (self.share - 0.03).max(0.5); } else if self.gap < 0.027 { self.share = (self.share + 0.015).min(1.0); } }
        let done = !moving && self.sorted == Some(look);
        let (f, light, look_) = (self.now.lens(w, h), self.light, self.look());
        let how = if done { How { f, light, look: look_, ..BEST } } else { How { f, light, look: look_, share: if self.always_best { 1.0 } else { self.share }, ..QUICK } };
        // Nothing to show until the first sort is back.
        if self.scene.is_some() && self.count == 0 { return None; }
        Some(Next { look, how, moving, done })
    }
    fn paint(&mut self, n: &Next, to: &wgpu::TextureView) {
        self.painter.paint(&self.gpu, self.scene.as_ref(), self.count, &n.look, &n.how, to);
        if n.done && self.scene.is_some() { self.drawn = true; }
    }
    /// Draws, if there is something new. True if it should be called again at once.
    pub fn draw(&mut self, to: &wgpu::TextureView) -> bool {
        self.catch_up();
        if !self.need { return false; }
        self.need = match self.next() { Some(n) => { self.paint(&n, to); n.moving } None => false };
        self.need
    }
    pub fn trouble(&self) -> &str { &self.trouble }
    pub fn state(&self) -> State {
        let home = self.goal == Camera { turn: self.goal.turn, ..self.home } && ((self.goal.turn - self.home.turn) / std::f32::consts::TAU).fract().abs() < 1e-4 && self.light_goal == self.home_light;
        State { phase: self.phase, drawn: self.drawn, home, splats: self.scene.as_ref().map_or(0, |s| s.at.len() as u64), light: self.light_goal, lens: self.goal.mm }
    }
}

/// The kept opening view of a file that has a new name.
pub fn renamed(from: &Path, to: &Path) { note(|n| if let Some(v) = n.remove(from.to_string_lossy().as_ref()) { n.insert(to.to_string_lossy().into_owned(), v); }); }

/// The opening view of a file as a picture, then one turn around it in pictures half as wide. Returns the number of splats, 0 if it can't be opened.
pub fn cover(file: &Path, (w, h): (u32, u32), turns: u32, mut picture: impl FnMut(&[u8], u32, u32)) -> u64 {
    let (g, mut sorter) = (Gpu::new(), Sorter::default());
    let s = match load::open(file) { Ok(c) if !c.splats.is_empty() => Scene::new(&g, c), Ok(_) => return 0, Err(e) => { eprintln!("{e}"); return 0 } };
    let (c, light) = opening(&g, &s, file);
    picture(&shoot(&g, &s, &mut Studio::new(&g, &s, (w, h)), &mut sorter, &c, (light, 0.0), (w, h)), w, h);
    let small = (w / 2, h / 2);
    let mut studio = Studio::new(&g, &s, small);
    for k in 0..turns {
        let c = Camera { turn: c.turn + k as f32 / turns as f32 * std::f32::consts::TAU, ..c };
        picture(&shoot(&g, &s, &mut studio, &mut sorter, &c, (light, 0.0), small), small.0, small.1);
    }
    s.at.len() as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    /// SPLAT=a file: the picture with a LUT is the picture without it, put through the LUT.
    #[test]
    #[ignore]
    fn a_look_colours_the_picture() {
        let (file, g) = (PathBuf::from(std::env::var("SPLAT").unwrap()), Gpu::new());
        let s = Scene::new(&g, load::open(&file).unwrap());
        let (c, light) = opening(&g, &s, &file);
        let n = 33usize;
        let l = lut::Lut { size: 33, to: (0..n * n * n).map(|i| { let c = [i % n, i / n % n, i / n / n].map(|v| v as f32 / 32.0); [c[2].sqrt(), c[0] * c[1], 1.0 - c[0]] }).collect() };
        let mut studio = Studio::new(&g, &s, (640, 400));
        studio.painter.set_cube(&g, gpu::cube(&g, &l));
        let mut sorter = Sorter::default();
        let mut take = |look| shoot(&g, &s, &mut studio, &mut sorter, &c, (light, look), (640, 400));
        let (plain, half, full) = (take(0.0), take(0.5), take(1.0));
        let (mut off, mut off_half) = (0.0, 0.0);
        for i in (0..plain.len()).step_by(3) {
            let p: [f32; 3] = std::array::from_fn(|k| plain[i + k] as f32 / 255.0);
            for (k, v) in l.at(p).into_iter().enumerate() { off += (full[i + k] as f32 - v * 255.0).abs(); off_half += (half[i + k] as f32 - (v + p[k]) * 127.5).abs(); }
        }
        let n = plain.len() as f32;
        println!("on average {} and {} of 255 off", off / n, off_half / n);
        assert!(off / n < 2.0 && off_half / n < 1.5);
        assert!(plain.iter().zip(&full).filter(|(a, b)| a.abs_diff(**b) > 20).count() > plain.len() / 2);
    }
}
