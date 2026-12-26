//! What the Mac app calls (app/engine.h), and the thread that draws for it.
use super::*;
use std::{alloc::{GlobalAlloc, Layout, System}, ffi::{CStr, c_char, c_void}, sync::Mutex};

type Done = extern "C" fn(*mut c_void, *const u8, u32, u32);
struct Context(*mut c_void);
unsafe impl Send for Context {}

/// `None` on the line: look at the news.
pub struct Engine { line: mpsc::Sender<Option<Cmd>>, told: Arc<Mutex<(State, String)>> }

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

/// The engine's thread, with the part of the window it draws on.
struct Stage { live: Live, surface: wgpu::Surface<'static>, setup: wgpu::SurfaceConfiguration, told: Arc<Mutex<(State, String)>>, changed: extern "C" fn() }

impl Stage {
    /// Draws one picture. True if another should follow at once.
    fn draw(&mut self) -> bool {
        let l = &mut self.live;
        l.catch_up();
        if l.size != (self.setup.width, self.setup.height) { (self.setup.width, self.setup.height) = l.size; self.surface.configure(&l.gpu.dev, &self.setup); }
        let Some(n) = l.next() else { return false };
        use wgpu::CurrentSurfaceTexture::*;
        match self.surface.get_current_texture() {
            Success(pic) | Suboptimal(pic) => { l.paint(&n, &pic.texture.create_view(&Default::default())); l.gpu.que.present(pic); n.moving }
            Outdated | Lost => { self.surface.configure(&l.gpu.dev, &self.setup); true }
            // covered by another window: the Mac says when it is seen again
            _ => false,
        }
    }
    fn tell(&self) {
        let new = self.live.state();
        { let mut t = self.told.lock().unwrap(); if t.0 == new { return; } *t = (new, self.live.trouble.clone()); }
        (self.changed)();
    }
    fn run(mut self, heard: mpsc::Receiver<Option<Cmd>>) {
        let mut need = true;
        loop {
            if !need { match heard.recv() { Ok(c) => if let Some(c) = c { self.live.hear(c) }, Err(_) => return } }
            while let Ok(c) = heard.try_recv() { if let Some(c) = c { self.live.hear(c); } }
            need = self.draw();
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
    let (line, heard) = mpsc::channel();
    let back = line.clone();
    let live = Live::new(gpu, setup.format, (setup.width, setup.height), move || { let _ = back.send(None); });
    let told = Arc::new(Mutex::new((State::default(), String::new())));
    let stage = Stage { live, surface, setup, told: told.clone(), changed };
    std::thread::Builder::new().name("drawing".into()).spawn(move || stage.run(heard)).expect("a thread to draw on");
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

impl Engine { fn say(&self, c: Cmd) { let _ = self.line.send(Some(c)); } }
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
#[unsafe(no_mangle)] pub extern "C" fn engine_picture(e: &Engine, width: u32, context: *mut c_void, done: Done) { let c = Context(context); e.say(Cmd::Picture(width, Box::new(move |p, w, h| { let c = c; done(c.0, p.as_ptr(), w, h) }))); }
#[unsafe(no_mangle)] pub unsafe extern "C" fn engine_renamed(from: *const c_char, to: *const c_char) { unsafe { renamed(&path(from), &path(to)) } }
#[unsafe(no_mangle)]
pub unsafe extern "C" fn engine_cover(file: *const c_char, w: u32, h: u32, turns: u32, context: *mut c_void, picture: Done) -> u64 { cover(&unsafe { path(file) }, (w, h), turns, |p, w, h| picture(context, p.as_ptr(), w, h)) }
