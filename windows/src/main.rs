//! Splat Viewer for Windows. The splats are read, sorted and drawn by the same engine as in the Mac app (../../src).
#![cfg_attr(windows, windows_subsystem = "windows")]
mod base;
mod covers;
mod hub;
mod install;
mod library;
mod look;
mod maker;
mod net;
mod os;
mod paired;
mod stage;
mod tools;
mod updates;
#[cfg(feature = "look")]
mod shots;

use base::*;
use egui::*;
use egui_wgpu::wgpu;
use install::Setup;
use library::Place;
use look::*;
use splat_engine::gpu::Gpu;
use std::{path::{Path, PathBuf}, sync::{Arc, mpsc}, time::{Duration, Instant}};
use winit::{application::ApplicationHandler, event::WindowEvent, event_loop::{ActiveEventLoop, ControlFlow, EventLoop}, window::{Fullscreen, Window, WindowId}};

pub const VERSION: &str = env!("APP_VERSION");
pub const GUIDE: &str = "https://github.com/Goodmancov2/simpleGS#make-a-splat-from-a-video";

/// What stands in the middle, over the page.
pub enum Sheet { Help, Settings, Update, Rename { file: PathBuf, text: String, problem: Option<String> }, Repo { text: String, problem: Option<String>, busy: bool }, Message(String, String) }

pub struct App {
    pub post: Post, pub keep: Keep, pub library: library::Library, pub covers: covers::Covers, pub stage: stage::Stage, pub luts: stage::Luts, pub hub: hub::Hub, pub updates: updates::Updates, pub tools: tools::Tools, pub maker: maker::Maker,
    pub sheet: Option<Sheet>, pub setup: Setup, pub logo: TextureHandle, /// a dialog is open
    pub asking: bool, /// look at what was copied, for the sheet that has just opened
    paste: bool, pub quit: bool, /// from the small window to the whole app
    pub grow: bool, /// something has finished
    pub attention: bool, window: Option<Arc<Window>>,
}

/// The app looks at the copied text itself, once, when the sheet opens.
pub fn copied(ctx: &Context) -> Option<String> { ctx.data_mut(|d| d.remove_temp(Id::unique("copied"))) }

impl App {
    fn new(gpu: Gpu, post: Post, ctx: &Context, setup: Setup) -> App {
        look::dress(ctx);
        let keep = Keep::load();
        let i = image::load_from_memory(include_bytes!("../icon.png")).unwrap().to_rgba8();
        let logo = ctx.load_texture("logo", ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i), TextureOptions::LINEAR);
        let mut a = App { library: library::Library::load(&keep), covers: Default::default(), stage: stage::Stage::new(gpu, &keep), luts: Default::default(), hub: hub::Hub::load(&keep), updates: Default::default(), tools: Default::default(), maker: maker::Maker::load(&keep), sheet: None, setup, logo, asking: false, paste: false, quit: false, grow: false, attention: false, window: None, post, keep };
        a.look_luts();
        if a.setup == Setup::No { a.collect(); }
        a
    }
    /// Asks for a file or folder in a dialog of the system's own, away from the window's thread.
    pub fn ask<T: Send + 'static>(&mut self, set: impl FnOnce(rfd::FileDialog) -> Option<T> + Send + 'static, then: impl FnOnce(&mut App, &Context, T) + Send + 'static) {
        if self.asking { return; }
        self.asking = true;
        let w = self.window.clone();
        let show = move || { let mut d = rfd::FileDialog::new(); if let Some(w) = w { d = d.set_parent(&os::Owner(w)); } set(d) };
        let end = |a: &mut App, c: &Context, r: Option<T>| { a.asking = false; if let Some(r) = r { then(a, c, r); } };
        if cfg!(windows) { self.post.after(show, end) } else { self.post.tell(move |a, c| { let r = show(); end(a, c, r) }) }
    }
    pub fn message(&mut self, head: &str, text: &str) { self.sheet = Some(Sheet::Message(head.into(), text.into())); }
    pub fn rename_sheet(&mut self, f: &Path) { self.sheet = Some(Sheet::Rename { file: f.into(), text: stem(f), problem: None }); }
    fn in_splat(&self) -> bool { self.stage.file.is_some() && !self.maker.showing }

    fn ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        // a picture is looked at in the dark
        ctx.set_theme(if self.in_splat() { ThemePreference::Dark } else { ThemePreference::System });
        if self.setup != Setup::No { return self.setup_page(ui); }
        for f in ctx.input(|i| i.raw.dropped_files.clone()) { self.take(f.path()); }
        let full = ui.max_rect();
        let s = look::of(ui);
        if self.in_splat() {
            ui.scope_builder(UiBuilder::new().max_rect(full).id_salt("stage"), |ui| self.stage_page(ui));
            self.top(ui, full, true);
        } else {
            ui.painter().rect_filled(full, 0.0, s.page);
            let open = ctx.animate_bool_with_time(Id::unique("side"), self.sidebar_open(), 0.16);
            let wide = 232.0 * open;
            if open > 0.0 { let r = Rect::from_min_size(full.min + vec2(wide - 232.0, 0.0), vec2(232.0, full.height())); ui.scope_builder(UiBuilder::new().max_rect(r).id_salt("side"), |ui| self.sidebar(ui)); }
            let rest = full.with_min_x(full.left() + wide);
            let page = rest.with_min_y(rest.top() + 60.0);
            ui.scope_builder(UiBuilder::new().max_rect(page).id_salt("page"), |ui| {
                ui.set_clip_rect(page);
                if self.maker.showing { self.creator(ui) } else { match self.library.here() { Place::Repo(r) => self.repo_shelf(ui, &r), _ => self.shelf(ui) } }
            });
            self.top(ui, rest, false);
        }
        // settings, in the bottom right corner
        let b = Rect::from_min_size(full.max - vec2(52.0, 52.0), vec2(36.0, 36.0));
        ui.scope_builder(UiBuilder::new().max_rect(b).id_salt("settings"), |ui| if round(ui, Icon::Gear, "Settings", true) { self.sheet = Some(Sheet::Settings); });
        if ctx.input(|i| i.raw.hovered_files.iter().any(|_| true)) { ui.painter().rect(full.shrink(6.0), 14.0, s.tint.gamma_multiply(0.12), Stroke::new(3.0, s.tint), StrokeKind::Inside); }
        self.sheets(&ctx);
        if self.sheet.is_none() && !Popup::is_any_open(&ctx) && ctx.input(|i| i.key_pressed(Key::Escape) || i.pointer.button_pressed(PointerButton::Extra1)) {
            if self.window.as_ref().is_some_and(|w| w.fullscreen().is_some()) { self.window.as_ref().unwrap().set_fullscreen(None); } else if self.maker.showing { self.maker.showing = false } else if !self.library.path.is_empty() { self.back() }
        }
        if ctx.input(|i| i.key_pressed(Key::F11)) && let Some(w) = &self.window { w.set_fullscreen(if w.fullscreen().is_some() { None } else { Some(Fullscreen::Borderless(None)) }); }
        if ctx.input(|i| i.key_pressed(Key::F1)) { self.sheet = Some(Sheet::Help); }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::O)) { self.ask(|d| d.set_title("Open a splat").add_filter("Splats and videos", &[&library::KINDS[..], &library::FILMS[..]].concat()).pick_file(), |a, _, p| a.take(&p)); }
    }

    /// The row at the top: where you are, the switch in the middle of the window, and what can be done here.
    fn top(&mut self, ui: &mut Ui, r: Rect, over: bool) {
        let s = look::of(ui);
        let row = Rect::from_min_size(r.min + vec2(12.0, 12.0), vec2(r.width() - 24.0, 36.0));
        let window = ui.ctx().content_rect();
        let middle = Rect::from_center_size(pos2(window.center().x.max(r.left() + 270.0), row.center().y), vec2(176.0, 36.0));
        ui.scope_builder(UiBuilder::new().max_rect(row.with_max_x(middle.left() - 10.0)).id_salt("left").layout(Layout::left_to_right(Align::Center)), |ui| {
            if !over && round(ui, Icon::Sidebar, "Show or hide the sidebar", true) { self.flip_sidebar(); }
            if !self.maker.showing && !self.library.path.is_empty() && round(ui, Icon::Back, "Back", true) { self.back(); }
            let (a, b) = if self.maker.showing { return } else if over { self.stage_title() } else { self.shelf_title() };
            let w = ui.available_width() - if over { 28.0 } else { 6.0 };
            if w < 30.0 { return; }
            let (a, b) = (fit(ui, &a, bold(14.5), s.text, w), fit(ui, &b, plain(11.5), s.soft, w));
            let size = vec2(a.size().x.max(b.size().x), 36.0);
            let (q, _) = ui.allocate_exact_size(size + vec2(if over { 28.0 } else { 6.0 }, 0.0), Sense::hover());
            if over { plate(ui.painter(), q, 18.0, &s); }
            let at = q.min + vec2(if over { 14.0 } else { 4.0 }, 0.0);
            if b.text().is_empty() { ui.painter().galley(at + vec2(0.0, 18.0 - a.size().y / 2.0), a, s.text); } else { ui.painter().galley(at + vec2(0.0, 1.0), a, s.text); ui.painter().galley(at + vec2(0.0, 19.0), b, s.soft); }
        });
        ui.scope_builder(UiBuilder::new().max_rect(middle).id_salt("middle"), |ui| if let Some(n) = segments(ui, &["Viewer", "Creator"], self.maker.showing as usize, 88.0, true) { self.maker.showing = n == 1; if n == 1 { self.film(vec![]); } });
        ui.scope_builder(UiBuilder::new().max_rect(row.with_min_x(middle.right() + 10.0)).id_salt("right").layout(Layout::right_to_left(Align::Center)), |ui| {
            if self.maker.showing { return; }
            if over { return self.stage_buttons(ui); }
            let w = (ui.available_width() - 44.0).min(210.0);
            if w > 70.0 {
                let (q, _) = ui.allocate_exact_size(vec2(w, 36.0), Sense::hover());
                ui.painter().rect_filled(q, 18.0, s.fill);
                icon(ui.painter(), Icon::Search, q.left_center() + vec2(18.0, 0.0), 16.0, s.soft);
                let full = !self.library.search.is_empty();
                let inside = Rect::from_min_max(q.min + vec2(32.0, 10.0), q.max - vec2(if full { 32.0 } else { 12.0 }, 8.0));
                let a = { let mut ui = ui.new_child(UiBuilder::new().max_rect(inside).layout(Layout::left_to_right(Align::Center))); ui.add(TextEdit::singleline(&mut self.library.search).hint_text(RichText::new("Search").color(s.soft)).frame(Frame::NONE).desired_width(inside.width())) };
                if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) { a.request_focus(); }
                if full { let b = Rect::from_center_size(q.right_center() - vec2(18.0, 0.0), vec2(26.0, 26.0)); if small(&mut ui.new_child(UiBuilder::new().max_rect(b)), Icon::Close, "Clear") { self.library.search.clear(); } }
            }
            match self.library.here() { Place::Repo(r) => if round(ui, Icon::Refresh, "Check GitHub for new splats", !self.hub_busy()) { self.look_repo(&r, true); }, Place::Folder(_) => self.sort_button(ui), Place::Recent => {} }
        });
    }

    fn sheets(&mut self, ctx: &Context) {
        let Some(mut s) = self.sheet.take() else { return };
        let mut go = false;
        let out = match &mut s {
            Sheet::Help => sheet(ctx, "help", 400.0, |ui| { stage::moving_around(ui); ends(ui, |ui| go = button(ui, "Done", Kind::Main, true)); }),
            Sheet::Message(a, b) => sheet(ctx, "message", 360.0, |ui| { title(ui, a.clone()); soft(ui, b.clone()); ends(ui, |ui| go = button(ui, "OK", Kind::Main, true)); }) || ctx.input(|i| i.key_pressed(Key::Enter)),
            Sheet::Update => sheet(ctx, "update", 400.0, |ui| go = self.update_sheet(ui)) && !matches!(self.updates, updates::Updates::Fetching(..)),
            Sheet::Rename { file, text, problem } => sheet(ctx, "rename", 340.0, |ui| {
                title(ui, "Rename");
                let a = field(ui, text, "Name", 322.0);
                if ui.memory(|m| m.focused().is_none()) && !a.lost_focus() { a.request_focus(); }
                let mut yes = entered(ui, &a);
                if let Some(t) = problem.clone() { red(ui, t); }
                ends(ui, |ui| { yes |= button(ui, "Rename", Kind::Main, !text.trim().is_empty()); go = button(ui, "Cancel", Kind::Plain, true); });
                if yes { *problem = self.rename(file, text); go = problem.is_none(); }
            }),
            Sheet::Repo { .. } => {
                // what it does may close it or change what it says
                let Sheet::Repo { text, problem, busy } = &mut s else { unreachable!() };
                let mut yes = false;
                let out = sheet(ctx, "repository", 400.0, |ui| {
                    title(ui, "Add GitHub Repository");
                    soft(ui, "Paste a link to a public repository. Its splats appear in the library, and you choose which to download.");
                    let a = field(ui, text, "github.com/owner/repository", 382.0);
                    if a.changed() { *problem = None; }
                    if ui.memory(|m| m.focused().is_none()) && !a.lost_focus() { a.request_focus(); }
                    yes = entered(ui, &a);
                    if let Some(t) = problem.clone() { red(ui, t); }
                    ends(ui, |ui| { yes |= button(ui, "Add", Kind::Main, !*busy && !text.trim().is_empty()); go = button(ui, "Cancel", Kind::Plain, true); if *busy { ui.spinner(); } });
                });
                let (t, busy) = (text.clone(), *busy);
                if out || go { return; }
                self.sheet = Some(s);
                if yes && !busy && !t.trim().is_empty() { self.add_repo(&t); }
                return;
            }
            Sheet::Settings => {
                let tall = ctx.content_rect().height() - 90.0;
                sheet(ctx, "settings", 500.0, |ui| {
                    ui.horizontal(|ui| { title(ui, "Settings"); ui.with_layout(Layout::right_to_left(Align::Center), |ui| go = small(ui, Icon::Close, "Close")); });
                    ScrollArea::vertical().max_height(tall - 60.0).min_scrolled_height(tall - 60.0).show(ui, |ui| self.settings(ui));
                })
            }
        };
        // a message may have taken its place meanwhile
        if !out && !go && self.sheet.is_none() { self.sheet = Some(s); }
    }
    fn settings(&mut self, ui: &mut Ui) {
        self.update_card(ui);
        card(ui, "GitHub Repositories", |ui, c| {
            for r in self.hub.repos.clone() { let t = format!("{}/{}", r.owner, r.name); let (a, b) = c.free(ui, |ui| ui.horizontal(|ui| (link(ui, &t), ui.with_layout(Layout::right_to_left(Align::Center), |ui| small(ui, Icon::Remove, "Remove from the sidebar. Downloaded splats are kept.")).inner)).inner); if a { os::open(&r.page()); } if b { self.remove_repo(&r); } }
            if c.free(ui, |ui| link(ui, "Add Repository…")) { self.paste = true; self.post.tell(|a, c| a.add_repo_sheet(c)); }
            let t = self.downloads().map_or("Add a folder to the sidebar to keep downloads in.".into(), |d| format!("Downloaded splats are kept in {}.", d.display()));
            c.free(ui, |ui| soft(ui, t));
        });
        self.tools_card(ui);
        card(ui, "Colour", |ui, c| { let t = self.luts.folder.as_deref().map_or("Not chosen yet".into(), text); if c.row(ui, "LUTs Folder", &t, |ui| button(ui, "Choose…", Kind::Plain, true)) { self.choose_luts(); } });
        card(ui, "Help", |ui, c| { if c.row(ui, "Moving Around", "What the mouse and the keys do.", |ui| button(ui, "Show", Kind::Plain, true)) { self.post.tell(|a, _| a.sheet = Some(Sheet::Help)); } if c.row(ui, "Free software in this app", "", |ui| link(ui, "Licences")) { os::open("https://github.com/Goodmancov2/simpleGS/blob/main/THIRD-PARTY-LICENCES.txt"); } });
    }
}

// ---- the window

/// Draws the interface onto anything.
pub struct Canvas { pub renderer: egui_wgpu::Renderer }
impl Canvas {
    pub fn new(g: &Gpu, format: wgpu::TextureFormat) -> Canvas { Canvas { renderer: egui_wgpu::Renderer::new(&g.dev, format, Default::default()) } }
    pub fn paint(&mut self, g: &Gpu, ctx: &Context, out: FullOutput, size: [u32; 2], to: Option<&wgpu::TextureView>) {
        for (id, all) in &out.textures_delta.set { for d in all { self.renderer.update_texture(&g.dev, &g.que, *id, d); } }
        if let Some(to) = to {
            let jobs = ctx.tessellate(out.shapes, out.pixels_per_point);
            let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: size, pixels_per_point: out.pixels_per_point };
            let mut e = g.dev.create_command_encoder(&Default::default());
            let more = self.renderer.update_buffers(&g.dev, &g.que, &mut e, &jobs, &screen);
            { let mut p = e.begin_render_pass(&wgpu::RenderPassDescriptor { label: None, color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: to, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })], depth_stencil_attachment: None, timestamp_writes: None, occlusion_query_set: None, multiview_mask: None }).forget_lifetime();
              self.renderer.render(&mut p, &jobs, &screen); }
            g.que.submit(more.into_iter().chain([e.finish()]));
        }
        for id in &out.textures_delta.free { self.renderer.free_texture(id); }
    }
}

struct Shown { window: Arc<Window>, surface: wgpu::Surface<'static>, setup: wgpu::SurfaceConfiguration, canvas: Canvas, state: egui_winit::State, app: App, seen: bool, dark: Option<bool> }
struct Main { shown: Option<Shown>, ctx: Context, post: Post, todo: Option<mpsc::Receiver<Box<dyn FnOnce(&mut App, &Context) + Send>>>, open: Vec<PathBuf>, setup: Setup, wake: Option<Instant> }

impl Main {
    fn show(&mut self, el: &ActiveEventLoop) {
        let small = self.setup != Setup::No;
        let i = image::load_from_memory(include_bytes!("../icon.png")).unwrap();
        let i = image::imageops::resize(&i, 64, 64, image::imageops::FilterType::Triangle);
        let a = Window::default_attributes().with_title("Splat Viewer").with_visible(false).with_resizable(!small).with_window_icon(winit::window::Icon::from_rgba(i.into_raw(), 64, 64).ok());
        let a = if small { a.with_inner_size(winit::dpi::LogicalSize::new(480.0, 400.0)) } else { a.with_inner_size(winit::dpi::LogicalSize::new(1180.0, 760.0)).with_min_inner_size(winit::dpi::LogicalSize::new(860.0, 520.0)) };
        let window = Arc::new(el.create_window(a).expect("a window"));
        let gpu = Gpu::new();
        let surface = gpu.instance.create_surface(window.clone()).expect("a picture in the window");
        let n = window.inner_size();
        let mut setup = surface.get_default_config(&gpu.adapter, n.width.max(1), n.height.max(1)).expect("a picture in the window");
        let all = surface.get_capabilities(&gpu.adapter).formats;
        setup.format = [wgpu::TextureFormat::Bgra8Unorm, wgpu::TextureFormat::Rgba8Unorm].into_iter().find(|f| all.contains(f)).unwrap_or(all[0]);
        setup.present_mode = wgpu::PresentMode::Fifo;
        setup.desired_maximum_frame_latency = 1;
        surface.configure(&gpu.dev, &setup);
        let canvas = Canvas::new(&gpu, setup.format);
        let state = egui_winit::State::new(self.ctx.clone(), ViewportId::ROOT, &window, Some(window.scale_factor() as f32), window.theme(), Some(gpu.dev.limits().max_texture_dimension_2d as usize));
        let mut app = App::new(gpu, self.post.clone(), &self.ctx, self.setup.clone());
        app.window = Some(window.clone());
        if !small { app.look_quietly(); for f in self.open.drain(..) { app.take(&f); } }
        self.shown = Some(Shown { window, surface, setup, canvas, state, app, seen: false, dark: None });
        self.draw(el); // Windows doesn't ask for pictures of a window that isn't there yet
    }
    fn draw(&mut self, el: &ActiveEventLoop) {
        let Some(v) = &mut self.shown else { return };
        while let Ok(f) = self.todo.as_ref().unwrap().try_recv() { f(&mut v.app, &self.ctx); }
        let n = v.window.inner_size();
        if n.width == 0 || n.height == 0 { return; }
        if (n.width, n.height) != (v.setup.width, v.setup.height) { (v.setup.width, v.setup.height) = (n.width, n.height); v.surface.configure(&v.app.stage.gpu.dev, &v.setup); }
        if v.app.paste { v.app.paste = false; if let Some(t) = v.state.clipboard_text() { self.ctx.data_mut(|d| d.insert_temp(Id::unique("copied"), t)); } }
        let raw = v.state.take_egui_input(&v.window);
        let app = &mut v.app;
        let mut out = self.ctx.run_ui(raw, |ui| app.ui(ui));
        v.state.handle_platform_output(&v.window, std::mem::take(&mut out.platform_output));
        let wait = out.viewport_output.get(&ViewportId::ROOT).map_or(Duration::MAX, |o| o.repaint_delay);
        let mut more = v.app.stage.draw(&mut v.canvas.renderer);
        let g = v.app.stage.gpu.clone();
        use wgpu::CurrentSurfaceTexture::*;
        match v.surface.get_current_texture() {
            Success(pic) | Suboptimal(pic) => { v.canvas.paint(&g, &self.ctx, out, [n.width, n.height], Some(&pic.texture.create_view(&Default::default()))); v.window.pre_present_notify(); g.que.present(pic); }
            Outdated | Lost => { v.surface.configure(&g.dev, &v.setup); v.canvas.paint(&g, &self.ctx, out, [n.width, n.height], None); more = true; }
            _ => v.canvas.paint(&g, &self.ctx, out, [n.width, n.height], None),
        }
        if !v.seen { v.seen = true; v.window.set_visible(true); }
        self.wake = None;
        if more || wait.is_zero() { v.window.request_redraw(); } else if let Some(t) = Instant::now().checked_add(wait) && wait < Duration::from_secs(3600) { self.wake = Some(t); }
        el.set_control_flow(self.wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
        // the frame of the window is as dark as what is in it
        let dark = self.ctx.global_style().visuals.dark_mode;
        if v.dark != Some(dark) {
            v.dark = Some(dark);
            #[cfg(windows)]
            { use winit::platform::windows::{Color, WindowExtWindows}; let c = look::skin(dark).page; v.window.set_title_background_color(Some(if v.app.in_splat() { Color::from_rgb(0, 0, 0) } else { Color::from_rgb(c.r(), c.g(), c.b()) })); v.window.set_title_text_color(if dark { Color::from_rgb(230, 230, 230) } else { Color::from_rgb(30, 30, 30) }); }
            v.window.request_redraw();
        }
        if std::mem::take(&mut v.app.attention) && !v.window.has_focus() { v.window.request_user_attention(Some(winit::window::UserAttentionType::Informational)); }
        if std::mem::take(&mut v.app.grow) { v.window.set_resizable(true); v.window.set_min_inner_size(Some(winit::dpi::LogicalSize::new(860.0, 520.0))); let _ = v.window.request_inner_size(winit::dpi::LogicalSize::new(1180.0, 760.0)); }
        if v.app.quit { el.exit(); }
    }
}
impl ApplicationHandler<()> for Main {
    fn resumed(&mut self, el: &ActiveEventLoop) { if self.shown.is_none() { self.show(el); } }
    fn user_event(&mut self, _: &ActiveEventLoop, _: ()) { if let Some(v) = &self.shown { v.window.request_redraw(); } }
    fn new_events(&mut self, _: &ActiveEventLoop, _: winit::event::StartCause) { if let Some(v) = &self.shown && self.wake.is_some_and(|t| t <= Instant::now()) { self.wake = None; v.window.request_redraw(); } }
    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        if let WindowEvent::RedrawRequested = e { return self.draw(el); }
        let Some(v) = &mut self.shown else { return };
        if let WindowEvent::CloseRequested = e { return el.exit(); }
        if let WindowEvent::Focused(true) = e { v.app.library.look(); }
        let r = v.state.on_window_event(&v.window, &e);
        if r.repaint || matches!(e, WindowEvent::Resized(_) | WindowEvent::Focused(_) | WindowEvent::Occluded(false)) { v.window.request_redraw(); }
        // Windows doesn't come back to us while a window is being sized, so it's drawn right away
        if cfg!(windows) && matches!(e, WindowEvent::Resized(_)) && v.seen { self.draw(el); }
    }
    fn exiting(&mut self, _: &ActiveEventLoop) { if let Some(v) = &mut self.shown { v.app.stop_tools(); } }
}

/// Only one copy at a time: a second one hands over the file it was asked to open and ends.
const DOOR: &str = "127.0.0.1:48713";
fn knock(files: &[PathBuf]) -> bool {
    use std::io::{Read, Write};
    let Ok(mut s) = std::net::TcpStream::connect_timeout(&DOOR.parse().unwrap(), Duration::from_millis(400)) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    #[cfg(windows)]
    unsafe { let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(windows::Win32::UI::WindowsAndMessaging::ASFW_ANY); }
    let t = format!("splat viewer\n{}\n\n", files.iter().map(|f| text(f)).collect::<Vec<_>>().join("\n"));
    let mut b = [0; 2];
    s.write_all(t.as_bytes()).is_ok() && s.read_exact(&mut b).is_ok() && &b == b"ok"
}
fn answer(post: Post) {
    use std::io::{BufRead, BufReader, Read, Write};
    let Ok(l) = std::net::TcpListener::bind(DOOR) else { return };
    std::thread::spawn(move || for mut s in l.incoming().flatten() {
        let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
        let mut lines = BufReader::new((&s).take(1 << 16)).lines().map_while(Result::ok);
        if lines.next().as_deref() != Some("splat viewer") { continue; }
        let files: Vec<_> = lines.take_while(|l| !l.is_empty()).map(PathBuf::from).filter(|p| p.exists()).collect();
        let _ = s.write_all(b"ok");
        post.tell(move |a, _| { if let Some(w) = &a.window { w.set_minimized(false); w.focus_window(); } for f in files { a.take(&f); } });
    });
}

fn main() {
    let words: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let is = |n: usize, t: &str| words.get(n).is_some_and(|w| w == t);
    if is(0, "--cover") && words.len() == 3 { std::process::exit(covers::make(Path::new(&words[1]), Path::new(&words[2]))); }
    #[cfg(feature = "look")]
    if is(0, "--shots") { return shots::take(&words[1..]); }
    let remove = is(0, "--uninstall");
    let mut files = vec![];
    // started by the version before it, which may take a moment to end
    if is(0, "--after") { for _ in 0..50 { if std::net::TcpStream::connect_timeout(&DOOR.parse().unwrap(), Duration::from_millis(100)).is_err() { break; } std::thread::sleep(Duration::from_millis(100)); } } else if !remove { files = words.iter().map(PathBuf::from).filter(|p| p.exists()).map(|p| std::path::absolute(&p).unwrap_or(p)).collect(); }
    let mut setup = install::first(remove);
    if setup == Setup::No && knock(&files) { return; }
    if remove && std::net::TcpStream::connect_timeout(&DOOR.parse().unwrap(), Duration::from_millis(400)).is_ok() { setup = Setup::Trouble("Splat Viewer is open. Close it, then remove it again.".into()); }
    let el = EventLoop::<()>::with_user_event().build().expect("a window");
    let wake = std::sync::Mutex::new(el.create_proxy());
    let (post, todo) = Post::new(move || { let _ = wake.lock().unwrap().send_event(()); });
    if setup == Setup::No { answer(post.clone()); install::tidy(); }
    let mut m = Main { shown: None, ctx: Context::default(), post, todo: Some(todo), open: files, setup, wake: None };
    let _ = el.run_app(&mut m);
}
