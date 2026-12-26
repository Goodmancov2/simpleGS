//! The engine of Splat Viewer: reads, sorts and draws splats on a thread of its own. The windows are Swift (../app), and
//! talk to it through the calls in app/engine.h.
mod camera;
mod gpu;
mod load;
mod lut;
mod order;

use camera::Camera;
use glam::Vec3;
use gpu::{Gpu, How, Painter, Scene, Studio};
use order::{Look, Sorter};
use rayon::prelude::*;
use std::{alloc::{GlobalAlloc, Layout, System}, ffi::{CStr, c_char, c_void}, path::{Path, PathBuf}, sync::{Arc, Mutex, mpsc}, time::Instant};

type PictureDone = extern "C" fn(*mut c_void, *const u8, u32, u32);
struct Context(*mut c_void);
unsafe impl Send for Context {}

enum Cmd {
    Open(PathBuf), Close, Loaded(PathBuf, Result<Box<Scene>, String>), Sorted(u32, Look, Vec<u32>),
    Size(u32, u32), Wake, Orbit(f32, f32), Slide(f32, f32), Zoom(f32), Focus(f32, f32), Walk(Vec3),
    Light(f32), Lens(f32), Look(Option<Box<lut::Lut>>), HowMuch(f32), NextUp, Home, Keep, Sharp(bool), Picture(u32, Context, PictureDone),
}
type Job = (u32, Arc<Vec<[f32; 4]>>, Look);

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Default)]
pub struct State { phase: i32, drawn: bool, home: bool, splats: u64, light: f32, lens: f32 }
const EMPTY: i32 = 0;
const OPENING: i32 = 1;
const READY: i32 = 2;
const FAILED: i32 = 3;

pub struct Engine { line: mpsc::Sender<Cmd>, told: Arc<Mutex<(State, String)>> }

const BACK: f32 = 0.067;
const BEST: How = How { f: 0.0, share: 1.0, finest: 400.0, light: 1.0, look: 0.0, back: BACK, solid: 0.992, skip: false };
const QUICK: How = How { finest: 100.0, solid: 0.95, skip: true, ..BEST };

/// macOS keeps big freed pieces of memory for next time. A splat's are too big for that, so they are asked for and given
/// back directly.
struct Memory;
const BIG: usize = 4 << 20;
unsafe extern "C" { fn mmap(at: *mut c_void, size: usize, allow: i32, how: i32, file: i32, from: i64) -> *mut c_void; fn munmap(at: *mut c_void, size: usize) -> i32; }
unsafe impl GlobalAlloc for Memory {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if l.size() < BIG || l.align() > 16384 { return unsafe { System.alloc(l) }; }
        // read and write; private, not a file
        let p = unsafe { mmap(std::ptr::null_mut(), l.size(), 3, 0x1002, -1, 0) };
        if p as isize == -1 { std::ptr::null_mut() } else { p as *mut u8 }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) { if l.size() < BIG || l.align() > 16384 { unsafe { System.dealloc(p, l) } } else { unsafe { munmap(p as *mut c_void, l.size()); } } }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 { if l.size() < BIG || l.align() > 16384 { unsafe { System.alloc_zeroed(l) } } else { unsafe { self.alloc(l) } } }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, size: usize) -> *mut u8 {
        if (l.size() < BIG && size < BIG) || l.align() > 16384 { return unsafe { System.realloc(p, l, size) }; }
        let new = unsafe { self.alloc(Layout::from_size_align_unchecked(size, l.align())) };
        if !new.is_null() { unsafe { std::ptr::copy_nonoverlapping(p, new, l.size().min(size)); self.dealloc(p, l); } }
        new
    }
}
#[global_allocator]
static MEMORY: Memory = Memory;

// ---- opening views kept between visits

fn notes_path() -> Option<PathBuf> { Some(PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support/Splat Viewer/views.json")) }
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

struct Shown { surface: wgpu::Surface<'static>, setup: wgpu::SurfaceConfiguration, painter: Painter }

/// Everything the engine's thread owns.
struct Show {
    gpu: Gpu, shown: Shown, line: mpsc::Sender<Cmd>, told: Arc<Mutex<(State, String)>>, changed: extern "C" fn(),
    scene: Option<Scene>, file: Option<PathBuf>, loading: bool, waiting: Option<PathBuf>, closed: bool, phase: i32, trouble: String, drawn: bool,
    now: Camera, goal: Camera, home: Camera, light: f32, light_goal: f32, home_light: f32, walk: Vec3, cube: Option<wgpu::TextureView>, how_much: f32,
    jobs: mpsc::Sender<Job>, turn_no: u32, asked: Option<Look>, sorted: Option<Look>, count: u32,
    last: Instant, gap: f32, share: f32, always_best: bool, need: bool,
}

impl Show {
    fn size(&self) -> (f32, f32) { (self.shown.setup.width as f32, self.shown.setup.height as f32) }
    fn look(&self) -> f32 { if self.cube.is_some() { self.how_much } else { 0.0 } }
    fn let_go(&mut self) {
        self.scene = None; self.count = 0; self.sorted = None; self.asked = None; self.turn_no += 1; self.drawn = false; self.walk = Vec3::ZERO; self.file = None;
        self.shown.painter.clear_scene();
        // the memory is only free once the last picture is finished with it
        let _ = self.gpu.dev.poll(wgpu::PollType::wait_indefinitely());
    }
    fn open(&mut self, file: PathBuf) {
        self.closed = false; self.phase = OPENING; self.need = true;
        // let go of the old scene first: two big ones may not fit in memory
        self.let_go();
        if self.loading { self.waiting = Some(file); return; }
        self.loading = true;
        let (g, line) = (self.gpu.clone(), self.line.clone());
        std::thread::spawn(move || { let r = load::open(&file).and_then(|c| if c.splats.is_empty() { Err("There are no splats in this file.".into()) } else { Ok(Box::new(Scene::new(&g, c))) }); let _ = line.send(Cmd::Loaded(file, r)); });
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
    fn hear(&mut self, c: Cmd) {
        let (w, h) = self.size();
        self.need = true;
        match c {
            Cmd::Open(f) => self.open(f),
            Cmd::Close => { self.let_go(); self.waiting = None; self.closed = true; self.phase = EMPTY; }
            Cmd::Loaded(file, r) => {
                self.loading = false;
                if let Some(next) = self.waiting.take() { drop(r); self.open(next); return; }
                if self.closed { return; }
                match r {
                    Ok(s) => {
                        let (c, light) = opening(&self.gpu, &s, &file);
                        (self.now, self.goal, self.home, self.light, self.light_goal, self.home_light) = (c, c, c, light, light, light);
                        self.shown.painter.show_scene(&self.gpu, &s);
                        self.scene = Some(*s); self.asked = None; self.sorted = None; self.count = 0; self.share = 0.75; self.gap = 0.03;
                        self.file = Some(file); self.phase = READY;
                    }
                    Err(e) => { self.trouble = e; self.phase = FAILED; }
                }
            }
            Cmd::Sorted(no, look, order) => if no == self.turn_no && let Some(s) = &self.scene { s.set_order(&self.gpu, &order); self.count = order.len() as u32; self.sorted = Some(look); },
            Cmd::Size(w, h) => if (w, h) != (self.shown.setup.width, self.shown.setup.height) && w > 0 && h > 0 {
                let v = &mut self.shown;
                (v.setup.width, v.setup.height) = (w, h);
                v.surface.configure(&self.gpu.dev, &v.setup);
                v.painter.resize(&self.gpu, (w, h));
                if let Some(s) = &self.scene { v.painter.show_scene(&self.gpu, s); }
            },
            Cmd::Wake => {}
            Cmd::Sharp(on) => self.always_best = on,
            Cmd::HowMuch(v) => self.how_much = v.clamp(0.0, 1.0),
            Cmd::Look(l) => { self.cube = l.map(|l| gpu::cube(&self.gpu, &l)); if let Some(c) = &self.cube { self.shown.painter.set_cube(&self.gpu, c.clone()); } }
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
            Cmd::Picture(wide, context, done) => {
                let k = (wide as f32 / w).max(1.0);
                let size = ((w * k) as u32, (h * k) as u32);
                let s = self.scene.as_ref().unwrap();
                let mut studio = Studio::new(&self.gpu, s, size);
                if let Some(c) = &self.cube { studio.painter.set_cube(&self.gpu, c.clone()); }
                let p = shoot(&self.gpu, s, &mut studio, &mut Sorter::default(), &self.now, (self.light, self.look()), size);
                self.asked = None; self.sorted = None; self.turn_no += 1;
                done(context.0, p.as_ptr(), size.0, size.1);
            }
        }
    }
    /// Draws one picture. True if another should follow at once.
    fn draw(&mut self) -> bool {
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
        if self.scene.is_some() && self.count == 0 { return false; }
        let v = &mut self.shown;
        use wgpu::CurrentSurfaceTexture::*;
        match v.surface.get_current_texture() {
            Success(pic) | Suboptimal(pic) => {
                v.painter.paint(&self.gpu, self.scene.as_ref(), self.count, &look, &how, &pic.texture.create_view(&Default::default()));
                self.gpu.que.present(pic);
                if done && self.scene.is_some() { self.drawn = true; }
                moving
            }
            Outdated | Lost => { v.surface.configure(&self.gpu.dev, &v.setup); true }
            // covered by another window: the Mac says when it is seen again
            _ => false,
        }
    }
    fn tell(&self) {
        let new = State { phase: self.phase, drawn: self.drawn, home: self.goal == Camera { turn: self.goal.turn, ..self.home } && ((self.goal.turn - self.home.turn) / std::f32::consts::TAU).fract().abs() < 1e-4 && self.light_goal == self.home_light, splats: self.scene.as_ref().map_or(0, |s| s.at.len() as u64), light: self.light_goal, lens: self.goal.mm };
        { let mut t = self.told.lock().unwrap(); if t.0 == new { return; } *t = (new, self.trouble.clone()); }
        (self.changed)();
    }
    fn run(mut self, heard: mpsc::Receiver<Cmd>) {
        loop {
            if !self.need { match heard.recv() { Ok(c) => self.hear(c), Err(_) => return } }
            while let Ok(c) = heard.try_recv() { self.hear(c); }
            self.need = self.draw();
            self.tell();
        }
    }
}

unsafe fn path(p: *const c_char) -> PathBuf { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned().into() }

#[unsafe(no_mangle)]
pub unsafe extern "C" fn engine_new(layer: *mut c_void, width: u32, height: u32, changed: extern "C" fn()) -> *mut Engine {
    let gpu = Gpu::new();
    // The view that owns the layer lives as long as the app.
    let surface = unsafe { gpu.instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(layer)) }.expect("a picture in the window");
    let mut setup = surface.get_default_config(&gpu.adapter, width.max(1), height.max(1)).expect("a picture in the window");
    setup.format = wgpu::TextureFormat::Bgra8Unorm;
    setup.color_space = wgpu::SurfaceColorSpace::Srgb;
    setup.present_mode = wgpu::PresentMode::Fifo;
    surface.configure(&gpu.dev, &setup);
    let painter = Painter::new(&gpu, setup.format, (setup.width, setup.height));
    let ((line, heard), (jobs, todo)) = (mpsc::channel(), mpsc::channel::<Job>());
    let back = line.clone();
    std::thread::spawn(move || { let mut s = Sorter::default(); while let Ok(mut j) = todo.recv() { while let Ok(newer) = todo.try_recv() { j = newer; } let v = s.sort(&j.1, &j.2); let _ = back.send(Cmd::Sorted(j.0, j.2, v)); } });
    let told = Arc::new(Mutex::new((State::default(), String::new())));
    let c = Camera::guess(&[]);
    let show = Show { gpu, shown: Shown { surface, setup, painter }, line: line.clone(), told: told.clone(), changed, scene: None, file: None, loading: false, waiting: None, closed: false, phase: EMPTY, trouble: String::new(), drawn: false, now: c, goal: c, home: c, light: 1.0, light_goal: 1.0, home_light: 1.0, walk: Vec3::ZERO, cube: None, how_much: 1.0, jobs, turn_no: 0, asked: None, sorted: None, count: 0, last: Instant::now(), gap: 0.03, share: 0.75, always_best: false, need: true };
    std::thread::Builder::new().name("drawing".into()).spawn(move || show.run(heard)).expect("a thread to draw on");
    Box::into_raw(Box::new(Engine { line, told }))
}
#[unsafe(no_mangle)]
pub extern "C" fn engine_state(e: &Engine) -> State { e.told.lock().unwrap().0 }
#[unsafe(no_mangle)]
pub unsafe extern "C" fn engine_trouble(e: &Engine, out: *mut u8, room: usize) -> usize {
    let t = e.told.lock().unwrap();
    let n = t.1.floor_char_boundary(room);
    unsafe { std::ptr::copy_nonoverlapping(t.1.as_ptr(), out, n) };
    n
}

impl Engine { fn say(&self, c: Cmd) { let _ = self.line.send(c); } }
#[unsafe(no_mangle)] pub unsafe extern "C" fn engine_open(e: &Engine, file: *const c_char) { e.say(Cmd::Open(unsafe { path(file) })); }
#[unsafe(no_mangle)] pub extern "C" fn engine_close(e: &Engine) { e.say(Cmd::Close); }
#[unsafe(no_mangle)] pub extern "C" fn engine_size(e: &Engine, w: u32, h: u32) { e.say(Cmd::Size(w, h)); }
#[unsafe(no_mangle)] pub extern "C" fn engine_wake(e: &Engine) { e.say(Cmd::Wake); }
#[unsafe(no_mangle)] pub extern "C" fn engine_orbit(e: &Engine, dx: f32, dy: f32) { e.say(Cmd::Orbit(dx, dy)); }
#[unsafe(no_mangle)] pub extern "C" fn engine_slide(e: &Engine, dx: f32, dy: f32) { e.say(Cmd::Slide(dx, dy)); }
#[unsafe(no_mangle)] pub extern "C" fn engine_zoom(e: &Engine, by: f32) { e.say(Cmd::Zoom(by)); }
#[unsafe(no_mangle)] pub extern "C" fn engine_focus(e: &Engine, x: f32, y: f32) { e.say(Cmd::Focus(x, y)); }
#[unsafe(no_mangle)] pub extern "C" fn engine_walk(e: &Engine, right: f32, up: f32, forward: f32) { e.say(Cmd::Walk(Vec3::new(right, up, forward))); }
#[unsafe(no_mangle)] pub extern "C" fn engine_light(e: &Engine, v: f32) { e.say(Cmd::Light(v)); }
#[unsafe(no_mangle)] pub extern "C" fn engine_lens(e: &Engine, mm: f32) { e.say(Cmd::Lens(mm)); }
/// Reads the LUT on the thread that asks. Returns the length of what went wrong, 0 if nothing did. No file: no look.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn engine_look(e: &Engine, file: *const c_char, out: *mut u8, room: usize) -> usize {
    if file.is_null() { e.say(Cmd::Look(None)); return 0; }
    match lut::open(&unsafe { path(file) }) {
        Ok(l) => { e.say(Cmd::Look(Some(Box::new(l)))); 0 }
        Err(t) => { let n = t.floor_char_boundary(room); unsafe { std::ptr::copy_nonoverlapping(t.as_ptr(), out, n) }; n }
    }
}
#[unsafe(no_mangle)] pub extern "C" fn engine_look_strength(e: &Engine, v: f32) { e.say(Cmd::HowMuch(v)); }
#[unsafe(no_mangle)] pub extern "C" fn engine_next_up(e: &Engine) { e.say(Cmd::NextUp); }
#[unsafe(no_mangle)] pub extern "C" fn engine_go_home(e: &Engine) { e.say(Cmd::Home); }
#[unsafe(no_mangle)] pub extern "C" fn engine_keep_view(e: &Engine) { e.say(Cmd::Keep); }
#[unsafe(no_mangle)] pub extern "C" fn engine_full_sharpness(e: &Engine, on: bool) { e.say(Cmd::Sharp(on)); }
#[unsafe(no_mangle)] pub extern "C" fn engine_picture(e: &Engine, width: u32, context: *mut c_void, done: PictureDone) { e.say(Cmd::Picture(width, Context(context), done)); }
#[unsafe(no_mangle)] pub unsafe extern "C" fn engine_renamed(from: *const c_char, to: *const c_char) {
    let (from, to) = unsafe { (path(from), path(to)) };
    note(|n| if let Some(v) = n.remove(from.to_string_lossy().as_ref()) { n.insert(to.to_string_lossy().into_owned(), v); });
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn engine_cover(file: *const c_char, w: u32, h: u32, turns: u32, context: *mut c_void, picture: PictureDone) -> u64 {
    let (file, g, mut sorter) = (unsafe { path(file) }, Gpu::new(), Sorter::default());
    let s = match load::open(&file) { Ok(c) if !c.splats.is_empty() => Scene::new(&g, c), Ok(_) => return 0, Err(e) => { eprintln!("{e}"); return 0 } };
    let (c, light) = opening(&g, &s, &file);
    let p = shoot(&g, &s, &mut Studio::new(&g, &s, (w, h)), &mut sorter, &c, (light, 0.0), (w, h));
    picture(context, p.as_ptr(), w, h);
    let small = (w / 2, h / 2);
    let mut studio = Studio::new(&g, &s, small);
    for k in 0..turns {
        let c = Camera { turn: c.turn + k as f32 / turns as f32 * std::f32::consts::TAU, ..c };
        let p = shoot(&g, &s, &mut studio, &mut sorter, &c, (light, 0.0), small);
        picture(context, p.as_ptr(), small.0, small.1);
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
