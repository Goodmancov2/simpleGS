//! The splat that is open: the picture that fills the window, the controls that float over it, and its colours (LUTs).
use crate::{App, base::*, look::{self, *}, os};
use egui::*;
use egui_wgpu::wgpu;
use splat_engine::{Cmd, EMPTY, FAILED, Live, OPENING, READY, State, gpu::Gpu, lut};
use std::path::{Path, PathBuf};

pub struct Stage {
    pub gpu: Gpu, pub file: Option<PathBuf>, live: Option<Live>, pic: Option<(wgpu::Texture, TextureId)>, want: (u32, u32), pub state: State, trouble: String,
    /// its size and date, for the side panel
    about: (u64, String), panel: bool, walk: Vec3, saving: bool,
}
type Vec3 = [f32; 3];

#[derive(Default)]
pub struct Luts { groups: Vec<(String, Vec<PathBuf>)>, pub folder: Option<PathBuf>, chosen: Option<PathBuf>, strength: f32, trouble: Option<String>, asked: u32 }
impl Luts { fn all(&self) -> Vec<PathBuf> { self.groups.iter().flat_map(|g| g.1.clone()).collect() } }

const LIGHT: (f32, f32) = (0.5, 3.0);
const LENS: (f32, f32) = (14.0, 200.0);

impl Stage {
    pub fn new(gpu: Gpu, k: &Keep) -> Stage { Stage { gpu, file: None, live: None, pic: None, want: (0, 0), state: State::default(), trouble: String::new(), about: (0, String::new()), panel: k.on("adjust", false), walk: [0.0; 3], saving: false } }
    fn say(&mut self, c: Cmd) { if let Some(l) = &mut self.live { l.hear(c); self.state = l.state(); } }
    /// Draws the splat into its own picture, if there is something new. True if it should come back at once.
    pub fn draw(&mut self, r: &mut egui_wgpu::Renderer) -> bool {
        let (Some(l), (w, h)) = (&mut self.live, self.want) else { return false };
        if self.file.is_none() || w == 0 || h == 0 { return false; }
        if self.pic.as_ref().is_none_or(|(t, _)| (t.width(), t.height()) != (w, h)) {
            let t = self.gpu.dev.create_texture(&wgpu::TextureDescriptor { label: None, size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rgba8Unorm, usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING, view_formats: &[] });
            let v = t.create_view(&Default::default());
            let id = match &self.pic { Some((_, id)) => { r.update_egui_texture_from_wgpu_texture(&self.gpu.dev, &v, wgpu::FilterMode::Nearest, *id); *id } None => r.register_native_texture(&self.gpu.dev, &v, wgpu::FilterMode::Nearest) };
            self.pic = Some((t, id));
            l.hear(Cmd::Size(w, h));
        }
        let more = l.draw(&self.pic.as_ref().unwrap().0.create_view(&Default::default()));
        let s = l.state();
        let new = s != self.state;
        if s.phase == FAILED { self.trouble = l.trouble().into(); }
        self.state = s;
        more || new
    }
}

impl App {
    pub fn open_splat(&mut self, f: &Path) {
        let post = self.post.clone();
        let g = &mut self.stage;
        if g.file.as_deref() == Some(f) { return; }
        let l = g.live.get_or_insert_with(|| { let w = post.wake.clone(); Live::new(g.gpu.clone(), wgpu::TextureFormat::Rgba8Unorm, (g.want.0.max(64), g.want.1.max(64)), move || w()) });
        l.hear(Cmd::Sharp(self.keep.on("sharp", false)));
        l.hear(Cmd::Open(f.into()));
        g.file = Some(f.into());
        g.state = State { phase: OPENING, ..Default::default() };
        let m = std::fs::metadata(f).ok();
        g.about = (m.as_ref().map_or(0, |m| m.len()), m.and_then(|m| m.modified().ok()).map(os::date).unwrap_or_default());
        self.lut_opened();
        (post.wake)();
    }
    pub fn close_splat(&mut self) {
        let g = &mut self.stage;
        if g.file.take().is_none() { return; }
        g.say(Cmd::Close);
        g.state = State { phase: EMPTY, ..Default::default() };
        g.walk = [0.0; 3];
    }
    fn light(&mut self, v: f32) { self.stage.say(Cmd::Light(v)); }
    fn keep_view(&mut self) { self.stage.say(Cmd::Keep); if let Some(f) = self.stage.file.clone() { self.remake_cover(&f); } }
    fn save_picture(&mut self) {
        let Some(f) = self.stage.file.clone() else { return };
        self.ask(move |d| d.set_title("Save this view").add_filter("PNG picture", &["png"]).set_directory(above(&f)).set_file_name(format!("{}.png", stem(&f))).save_file(), |a, _, to| {
            let post = a.post.clone();
            a.stage.saving = true;
            a.stage.say(Cmd::Picture(3840, Box::new(move |rgb, w, h| {
                let v = rgb.to_vec();
                post.after(move || image::RgbImage::from_raw(w, h, v).is_some_and(|i| i.save_with_format(&to, image::ImageFormat::Png).is_ok()), |a, _, good| {
                    a.stage.saving = false;
                    if !good { a.message("The picture wasn’t saved", "Check that there’s room on the disk and that you can save to this folder."); }
                });
            })));
        });
    }

    /// One splat, filling the window.
    pub fn stage_page(&mut self, ui: &mut Ui) {
        let (r, k) = (ui.max_rect(), ui.ctx().pixels_per_point());
        let s = look::of(ui);
        ui.painter().rect_filled(r, 0.0, Color32::BLACK);
        self.stage.want = ((r.width() * k).round() as u32, (r.height() * k).round() as u32);
        let a = ui.interact(r, Id::unique("splat"), Sense::click_and_drag());
        let Some(file) = self.stage.file.clone() else { return };
        let st = self.stage.state;
        let all = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        if st.drawn && let Some((_, id)) = &self.stage.pic { ui.painter().image(*id, r, all, Color32::WHITE); }
        // the cover stands in until the splat itself is on screen
        let gone = ui.ctx().animate_bool_with_time(Id::unique("cover gone").with(&file), st.drawn, 0.25);
        if gone < 1.0 && st.phase != FAILED {
            self.want_cover(&file);
            if let Some(p) = self.covers.get(&file).and_then(|c| c.picture.as_ref()) {
                let (a, b) = (p.resolution_vec2().x / p.resolution_vec2().y, r.width() / r.height());
                let part = if a > b { vec2(b / a, 1.0) } else { vec2(1.0, a / b) };
                ui.painter().image(p.id(), r, Rect::from_center_size(pos2(0.5, 0.5), part), Color32::WHITE.gamma_multiply(1.0 - gone));
            }
        }
        if st.phase == FAILED {
            let why = self.stage.trouble.clone();
            nothing(ui, Icon::Warning, &format!("“{}” Can’t Be Opened", stem(&file)), &why, |ui| if button(ui, "Show in Explorer", Kind::Plain, true) { os::show(&file); });
        }
        if st.phase == READY { self.moves(ui, &a, r, k); }

        // what floats over it
        let knows = self.keep.on("knows how to move", false);
        if st.drawn && !knows {
            let g = ui.painter().layout_no_wrap("Drag to look around. Scroll to move closer.".into(), plain(13.5), s.text);
            let b = Rect::from_center_size(pos2(r.center().x, r.bottom() - 44.0), g.size() + vec2(36.0, 20.0));
            plate(ui.painter(), b, b.height() / 2.0, &s);
            ui.painter().galley(b.center() - g.size() / 2.0, g, s.text);
        }
        if self.stage.panel && st.phase != FAILED { self.adjustments(ui, r, &file); }
    }
    /// The buttons at the top right.
    pub fn stage_buttons(&mut self, ui: &mut Ui) {
        let st = self.stage.state;
        let [a] = rounds(ui, [(Icon::Sliders, "Show or hide light, lens and file details", st.phase != FAILED)]);
        if a.clicked() { self.stage.panel = !self.stage.panel; self.keep.set("adjust", self.stage.panel); }
        let [a, b] = rounds(ui, [(Icon::Reset, "Go back to the opening view", st.phase == READY && !st.home), (Icon::Camera, "Save this view as a picture", st.phase == READY && !self.stage.saving)]);
        if a.clicked() { self.stage.say(Cmd::Home); }
        if b.clicked() { self.save_picture(); }
    }
    pub fn stage_title(&self) -> (String, String) {
        let st = self.stage.state;
        (self.stage.file.as_deref().map(stem).unwrap_or_default(), match st.phase { READY => splats(st.splats), FAILED => String::new(), _ => "Opening…".into() })
    }
    fn moves(&mut self, ui: &Ui, a: &Response, r: Rect, k: f32) {
        let mut touched = false;
        let (shift, d) = (ui.input(|i| i.modifiers.shift), a.drag_delta() * k);
        if a.dragged() && d != Vec2::ZERO {
            if a.dragged_by(PointerButton::Primary) && !shift { self.stage.say(Cmd::Orbit(d.x, d.y)) } else { self.stage.say(Cmd::Slide(d.x, d.y)) }
            touched = true;
        }
        if a.double_clicked() && let Some(p) = a.interact_pointer_pos() { self.stage.say(Cmd::Focus((p.x - r.left()) * k, (p.y - r.top()) * k)); }
        if a.hovered() {
            let (y, pinch) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
            if pinch != 1.0 { self.stage.say(Cmd::Zoom(-pinch.max(0.2).ln())); touched = true; } else if y != 0.0 { self.stage.say(Cmd::Zoom(-y * 0.003)); touched = true; }
        }
        if touched { self.keep.set("knows how to move", true); }
        // keys, unless something is being typed or a sheet is open
        let free = !ui.ctx().egui_wants_keyboard_input() && self.sheet.is_none() && ui.input(|i| i.focused);
        let on = |key: Key| if free && ui.input(|i| i.key_down(key) && !i.modifiers.command) { 1.0 } else { 0.0 };
        let walk = [on(Key::D) - on(Key::A), on(Key::E) - on(Key::Q), on(Key::W) - on(Key::S)];
        if walk != self.stage.walk { self.stage.walk = walk; self.stage.say(Cmd::Walk(walk.into())); }
        if !free { return; }
        let st = self.stage.state;
        let hit = |key: Key| ui.input(|i| i.key_pressed(key) && !i.modifiers.command);
        if hit(Key::R) { self.stage.say(Cmd::Home); }
        if hit(Key::B) { self.light([1.0, 1.35, 1.7, 2.1].into_iter().find(|v| *v > st.light + 0.01).unwrap_or(1.0)); }
        if hit(Key::CloseBracket) { self.stage.say(Cmd::Lens((st.lens * 1.12).min(LENS.1))); }
        if hit(Key::OpenBracket) { self.stage.say(Cmd::Lens((st.lens / 1.12).max(LENS.0))); }
        if hit(Key::U) { self.stage.say(Cmd::NextUp); }
        if hit(Key::L) { self.next_lut(); }
    }

    fn adjustments(&mut self, ui: &mut Ui, r: Rect, file: &Path) {
        let s = look::of(ui);
        let on = self.stage.state.phase == READY;
        let b = Rect::from_min_max(pos2(r.right() - 292.0, r.top() + 60.0), pos2(r.right() - 12.0, r.bottom() - 64.0));
        ui.interact(b, Id::unique("panel"), Sense::click_and_drag()); // what is under it doesn't move
        ui.scope_builder(UiBuilder::new().max_rect(b), |ui| {
            // no taller than what is in it
            let id = ui.scope_id().with("tall");
            let tall: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(b.height());
            plate(ui.painter(), Rect::from_min_size(b.min, vec2(b.width(), tall.min(b.height()))), 16.0, &s);
            let out = ScrollArea::vertical().max_height(b.height()).show(ui, |ui| Frame::new().inner_margin(Margin::symmetric(12, 12)).show(ui, |ui| ui.add_enabled_ui(on, |ui| {
                ui.set_width(b.width() - 24.0);
                let st = self.stage.state;
                card(ui, "", |ui, c| {
                    if let Some(v) = c.free(ui, |ui| dial(ui, "Light", format!("{:.0}%", st.light * 100.0), st.light, LIGHT, on)) { self.light(v); }
                    if let Some(v) = c.free(ui, |ui| dial(ui, "Lens", format!("{:.0} mm", st.lens), st.lens, LENS, on)) { self.stage.say(Cmd::Lens(v)); }
                });
                card(ui, "", |ui, c| {
                    if c.row(ui, "Opening View", "", |ui| button(ui, "Use This View", Kind::Plain, on && !st.home)) { self.keep_view(); }
                    if c.row(ui, "Way Up", "", |ui| button_wide(ui, "Turn", Kind::Plain, on, 0.0, 28.0).on_hover_text("Use this if the splat is on its side or upside down").clicked()) { self.stage.say(Cmd::NextUp); }
                    let mut v = self.keep.on("sharp", false);
                    if c.row(ui, "Full Sharpness", "Keeps every detail while moving, but turns less smoothly.", |ui| switch(ui, &mut v)) { self.keep.set("sharp", v); self.stage.say(Cmd::Sharp(v)); }
                });
                let about = self.stage.about.clone();
                card(ui, "File", |ui, c| {
                    for (n, v) in [("Splats", count(st.splats)), ("Size", size(about.0)), ("Modified", about.1)] { c.row(ui, n, "", |ui| { let s = look::of(ui); ui.label(RichText::new(v).color(s.soft)); }); }
                    c.row(ui, "Folder", "", |ui| { let t = name(&above(file)); let t = if t.chars().count() > 22 { t.chars().take(21).collect::<String>() + "…" } else { t }; if link(ui, &t) { os::show(file); } });
                });
                self.lut_card(ui, on);
            })));
            let now = out.content_size.y;
            if (now - tall).abs() > 0.5 { ui.data_mut(|d| d.insert_temp(id, now)); ui.ctx().request_repaint(); }
        });
    }
    fn lut_card(&mut self, ui: &mut Ui, on: bool) {
        let l = &self.luts;
        let (chosen, groups, folder) = (l.chosen.clone(), l.groups.clone(), l.folder.clone());
        let mut pick = None;
        card(ui, "Colour", |ui, c| {
            c.row(ui, "LUT", "", |ui| choice(ui, &chosen.as_deref().map(stem).unwrap_or("None".into()), 140.0, |ui| { ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                if item(ui, "None", Some(chosen.is_none())) { pick = Some(None); }
                for (g, v) in &groups {
                    if !g.is_empty() { let s = look::of(ui); ui.add_space(4.0); ui.horizontal(|ui| { ui.add_space(10.0); ui.label(RichText::new(g).font(bold(11.5)).color(s.soft)); }); }
                    for f in v { if item(ui, &stem(f), Some(chosen.as_ref() == Some(f))) { pick = Some(Some(f.clone())); } }
                }
            }); }));
            let mut v = self.luts.strength;
            c.free(ui, |ui| {
                ui.horizontal(|ui| { ui.label("Strength"); ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(format!("{:.0}%", v * 100.0))); });
                if slide(ui, &mut v, on && chosen.is_some()) { self.luts.strength = v; self.stage.say(Cmd::HowMuch(v)); self.keep_lut(); }
            });
            c.row(ui, "LUTs Folder", "", |ui| if link(ui, &folder.as_deref().map(name).unwrap_or("Choose…".into())) { self.show_luts(); });
        });
        if let Some(t) = &self.luts.trouble { red(ui, t.clone()); } else if self.luts.groups.is_empty() { soft(ui, "Put .cube files in this folder to use them here."); }
        if let Some(p) = pick { self.choose_lut(p); }
    }

    // ---- LUTs

    /// The folder chosen in Settings, else "LUTs" in the first folder of the library.
    pub fn look_luts(&mut self) {
        self.luts.folder = self.keep.text("luts folder").map(PathBuf::from).or_else(|| self.library.folders.first().map(|f| f.join("LUTs")));
        let Some(d) = self.luts.folder.clone() else { self.luts.groups.clear(); return };
        fn cubes(d: &Path, deep: usize) -> Vec<PathBuf> {
            let mut v = vec![];
            for p in std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| !name(p).starts_with('.')) { if p.is_dir() { if deep > 0 { v.extend(cubes(&p, deep - 1)); } } else if kind(&p) == "cube" { v.push(p); } }
            v.sort_by(|a, b| order(&stem(a), &stem(b)));
            v
        }
        self.post.after(move || {
            let mut g: Vec<_> = std::fs::read_dir(&d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir() && !name(p).starts_with('.')).map(|p| (name(&p), cubes(&p, 4))).collect();
            g.sort_by(|a, b| order(&a.0, &b.0));
            g.insert(0, (String::new(), cubes(&d, 0)));
            g.retain(|g| !g.1.is_empty());
            g
        }, |a, _, g| a.luts.groups = g);
    }
    pub fn choose_luts(&mut self) { self.ask(|d| d.set_title("Choose the LUTs folder").pick_folder(), |a, _, p| { a.keep.set("luts folder", text(&p)); a.look_luts(); }); }
    pub fn show_luts(&mut self) { let Some(d) = self.luts.folder.clone() else { return self.choose_luts() }; match std::fs::create_dir_all(&d) { Ok(_) => os::open(&text(&d)), Err(e) => self.luts.trouble = Some(e.to_string()) } }
    fn keep_lut(&mut self) {
        let Some(f) = self.stage.file.as_deref().map(text) else { return };
        let mut m = self.keep.get("luts").as_object().cloned().unwrap_or_default();
        match &self.luts.chosen { Some(c) => { m.insert(f, serde_json::json!({"lut": text(c), "strength": self.luts.strength})); } None => { m.remove(&f); } }
        self.keep.set("luts", m);
    }
    pub fn lut_renamed(&mut self, from: &Path, to: &Path) { if let Some(mut m) = self.keep.get("luts").as_object().cloned() && let Some(v) = m.remove(&text(from)) { m.insert(text(to), v); self.keep.set("luts", m); } }
    /// Puts back what the splat was last shown with.
    fn lut_opened(&mut self) {
        self.look_luts();
        let k = self.stage.file.as_deref().map(|f| self.keep.get("luts")[text(f)].clone()).unwrap_or_default();
        self.luts.strength = k["strength"].as_f64().unwrap_or(1.0) as f32;
        self.use_lut(k["lut"].as_str().map(PathBuf::from));
    }
    pub fn choose_lut(&mut self, p: Option<PathBuf>) { if self.luts.chosen.is_none() { self.luts.strength = 1.0; } self.use_lut(p); self.keep_lut(); }
    fn next_lut(&mut self) {
        let all = self.luts.all();
        if all.is_empty() { return; }
        let i = self.luts.chosen.as_ref().and_then(|c| all.iter().position(|a| a == c)).map_or(0, |i| i + 1);
        self.choose_lut(all.get(i).cloned());
    }
    fn use_lut(&mut self, p: Option<PathBuf>) {
        let l = &mut self.luts;
        (l.chosen, l.trouble) = (p.clone(), None);
        l.asked += 1;
        let (no, v) = (l.asked, l.strength);
        self.stage.say(Cmd::HowMuch(v));
        let Some(p) = p else { self.stage.say(Cmd::Look(None)); return };
        // reading a big one takes a moment
        self.post.after(move || lut::open(&p), move |a, _, r| if no == a.luts.asked { match r { Ok(l) => a.stage.say(Cmd::Look(Some(Box::new(l)))), Err(t) => { a.luts.trouble = Some(t); a.stage.say(Cmd::Look(None)); } } });
    }
}

/// A slider that moves in even steps of "times brighter" or "times longer".
fn dial(ui: &mut Ui, name: &str, says: String, v: f32, (a, b): (f32, f32), on: bool) -> Option<f32> {
    ui.horizontal(|ui| { ui.label(name); ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(says)); });
    let mut at = (v.clamp(a, b) / a).ln() / (b / a).ln();
    slide(ui, &mut at, on).then(|| a * (at * (b / a).ln()).exp())
}

pub fn moving_around(ui: &mut Ui) {
    title(ui, "Moving Around");
    card(ui, "", |ui, c| for (a, b) in [("Look around", "Drag"), ("Move closer or further", "Scroll or pinch"), ("Slide sideways", "Right-drag, or Shift-drag"), ("Turn around a spot", "Double-click it"), ("Walk", "W A S D"), ("Go down or up", "Q or E"), ("Reset the view", "R"), ("Change the light", "B"), ("Change the lens", "[ or ]"), ("Try the next LUT", "L"), ("Full screen", "F11"), ("Go back to the library", "Esc")] {
        c.row(ui, a, "", |ui| { let s = look::of(ui); ui.label(RichText::new(b).color(s.soft)); });
    });
}
