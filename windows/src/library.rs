//! The folders being browsed, what is in them, where the window is, and the two parts of the window that show it.
use crate::{App, base::*, hub::Repo, look::{self, *}, os};
use egui::*;
use std::{path::{Path, PathBuf}, time::SystemTime};

pub const KINDS: [&str; 4] = ["splatscene", "ply", "spz", "splat"];
pub const FILMS: [&str; 9] = ["mp4", "mov", "m4v", "mkv", "avi", "mts", "m2ts", "webm", "wmv"];
pub fn is_film(p: &Path) -> bool { FILMS.contains(&kind(p).as_str()) }

#[derive(Clone, PartialEq)]
pub struct Splat { pub path: PathBuf, pub size: u64, pub date: SystemTime }
#[derive(Clone, PartialEq)]
pub enum Place { Recent, Folder(PathBuf), Repo(Repo) }
#[derive(Clone, PartialEq)]
pub enum Step { Folder(PathBuf), Splat(PathBuf) }
#[derive(Default)]
pub struct Shelf { pub folders: Vec<(PathBuf, usize)>, pub splats: Vec<Splat>, missing: bool }

pub struct Library {
    pub folders: Vec<PathBuf>, pub recent: Vec<PathBuf>, pub place: Place, pub path: Vec<Step>, pub selected: Option<PathBuf>, pub search: String,
    /// goes up when the folders should be read again
    pub looks: u64, asked: Option<(Place, u64)>, read: Option<(Place, Shelf)>, side: bool, across: usize, reveal: bool,
}

pub fn splat(p: &Path) -> Option<Splat> {
    let k = kind(p);
    if !KINDS.contains(&k.as_str()) { return None; }
    let m = std::fs::metadata(p).ok().filter(|m| m.is_file())?;
    if k == "ply" {
        // many .ply files are ordinary 3D models
        use std::io::Read;
        let mut b = vec![];
        std::fs::File::open(p).ok()?.take(4096).read_to_end(&mut b).ok()?;
        if !b.windows(6).any(|w| w == b"f_dc_0") { return None; }
    }
    Some(Splat { path: p.into(), size: m.len(), date: m.modified().unwrap_or(SystemTime::UNIX_EPOCH) })
}
fn hidden(p: &Path) -> bool { name(p).starts_with(['.', '$']) }
fn inside(d: &Path, deep: usize, seen: &mut usize) -> usize {
    let mut n = 0;
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        *seen += 1;
        if *seen > 20_000 { break; }
        let p = e.path();
        if hidden(&p) { continue; }
        match e.file_type() { Ok(t) if t.is_dir() => if deep < 4 { n += inside(&p, deep + 1, seen) }, Ok(_) => if KINDS.contains(&kind(&p).as_str()) { n += 1 }, _ => {} }
    }
    n
}
fn read(place: &Place, recent: &[PathBuf]) -> Shelf {
    let Place::Folder(d) = place else { return Shelf { splats: recent.iter().filter_map(|p| splat(p)).collect(), ..Default::default() } };
    let Ok(all) = std::fs::read_dir(d) else { return Shelf { missing: true, ..Default::default() } };
    let mut s = Shelf::default();
    for p in all.flatten().map(|e| e.path()).filter(|p| !hidden(p)) {
        if p.is_dir() { let n = inside(&p, 1, &mut 0); if n > 0 { s.folders.push((p, n)); } } else if let Some(v) = splat(&p) { s.splats.push(v); }
    }
    s.folders.sort_by(|a, b| order(&name(&a.0), &name(&b.0)));
    s
}

impl Library {
    pub fn load(k: &Keep) -> Library {
        let folders = k.paths("folders").unwrap_or_default();
        let place = folders.first().cloned().map_or(Place::Recent, Place::Folder);
        Library { recent: k.paths("recent").unwrap_or_default(), folders, place, path: vec![], selected: None, search: String::new(), looks: 0, asked: None, read: None, side: k.on("sidebar", true), across: 1, reveal: false }
    }
    pub fn look(&mut self) { self.looks += 1; }
    /// The folder on screen, also when it is inside another one.
    pub fn here(&self) -> Place { self.path.iter().rev().find_map(|s| if let Step::Folder(f) = s { Some(Place::Folder(f.clone())) } else { None }).unwrap_or(self.place.clone()) }
}

impl App {
    pub fn go(&mut self, p: Place) { self.maker.showing = false; if self.library.place != p || !self.library.path.is_empty() { self.close_splat(); self.library.path.clear(); self.library.place = p; self.library.selected = None; self.library.search.clear(); self.next_cover(); } }
    pub fn back(&mut self) { if let Some(Step::Splat(_)) = self.library.path.pop() { self.close_splat(); self.next_cover(); } }
    pub fn open(&mut self, f: &Path) {
        self.maker.showing = false;
        if let Some(Step::Splat(_)) = self.library.path.last() { self.library.path.pop(); }
        self.library.path.push(Step::Splat(f.into()));
        self.open_splat(f);
        let r = &mut self.library.recent;
        r.retain(|p| p != f); r.insert(0, f.into()); r.truncate(24);
        let v = texts(r);
        self.keep.set("recent", v);
        self.library.look();
    }
    /// A file or folder from Explorer, a drop or a dialog.
    pub fn take(&mut self, p: &Path) {
        if p.is_dir() { self.add_folder(p) } else if is_film(p) { self.film(vec![p.into()]) } else if KINDS.contains(&kind(p).as_str()) { self.open(p) }
    }
    pub fn add_folder(&mut self, p: &Path) {
        if !self.library.folders.iter().any(|f| f == p) { self.library.folders.push(p.into()); self.keep_folders(); }
        self.go(Place::Folder(p.into()));
    }
    fn keep_folders(&mut self) { let v = texts(&self.library.folders); self.keep.set("folders", v); }
    pub fn ask_folder(&mut self) { self.ask(|d| d.set_title("Add a folder").pick_folder(), |a, _, p| a.add_folder(&p)); }
    /// Returns what went wrong, if anything.
    pub fn rename(&mut self, s: &Path, to: &str) -> Option<String> {
        let to = to.trim();
        if to.is_empty() || to == stem(s) { return None; }
        if clean(to) != to { return Some("A name can’t contain \\ / : * ? \" < > or |, or end with a full stop.".into()); }
        let new = above(s).join(format!("{to}.{}", s.extension().unwrap_or_default().to_string_lossy()));
        if new.exists() && text(&new).to_lowercase() != text(s).to_lowercase() { return Some(format!("There’s already a file called “{}” here.", name(&new))); }
        let old = App::cover_base(s);
        if let Err(e) = std::fs::rename(s, &new) { return Some(e.to_string()); }
        splat_engine::renamed(s, &new);
        self.cover_renamed(s, &old, &new);
        self.lut_renamed(s, &new);
        for p in &mut self.library.recent { if p == s { *p = new.clone(); } }
        let v = texts(&self.library.recent);
        self.keep.set("recent", v);
        self.library.selected = Some(new);
        self.library.look();
        None
    }

    // ---- the sidebar

    pub fn sidebar_open(&self) -> bool { self.library.side }
    pub fn flip_sidebar(&mut self) { self.library.side = !self.library.side; self.keep.set("sidebar", self.library.side); }
    pub fn sidebar(&mut self, ui: &mut Ui) {
        let s = look::of(ui);
        let r = ui.max_rect().shrink(8.0);
        ui.painter().rect(r, 14.0, s.side, Stroke::new(1.0, s.edge), StrokeKind::Inside);
        ui.scope_builder(UiBuilder::new().max_rect(r.shrink2(vec2(8.0, 10.0))), |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let now = if self.maker.showing { None } else { Some(self.library.place.clone()) };
            Panel::bottom("side end").resizable(false).show_separator_line(false).frame(Frame::NONE).show(ui, |ui| {
                self.making_row(ui);
                let (r, a) = ui.allocate_exact_size(vec2(74.0, 32.0), Sense::click());
                if a.hovered() { ui.painter().rect_filled(r, 8.0, s.over); }
                icon(ui.painter(), Icon::Plus, r.left_center() + vec2(17.0, 0.0), 17.0, s.text);
                ui.painter().text(r.left_center() + vec2(32.0, 0.0), Align2::LEFT_CENTER, "Add", plain(13.5), s.text);
                a.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Add"));
                Popup::menu(&a).show(|ui| {
                    ui.set_min_width(190.0);
                    if item(ui, "New Splat from Video…", None) { self.maker.showing = true; self.film(vec![]); }
                    split(ui);
                    if item(ui, "Folder…", None) { self.ask_folder(); }
                    if item(ui, "GitHub Repository…", None) { self.add_repo_sheet(ui.ctx()); }
                });
            });
            ScrollArea::vertical().show(ui, |ui| {
                ui.set_width(ui.available_width());
                if side_row(ui, Icon::Clock, "Recents", now == Some(Place::Recent)).clicked() { self.go(Place::Recent); }
                heading(ui, "Folders");
                let mut away = None;
                let mut moved = None;
                let all = self.library.folders.clone();
                for (n, f) in all.iter().enumerate() {
                    let a = side_row(ui, Icon::Folder, &name(f), now == Some(Place::Folder(f.clone()))).on_hover_text(text(f));
                    if a.clicked() { self.go(Place::Folder(f.clone())); }
                    Popup::context_menu(&a).show(|ui| {
                        if item(ui, "Show in Explorer", None) { os::show(f); }
                        if n > 0 && item(ui, "Move Up", None) { moved = Some((n, n - 1)); }
                        if n + 1 < all.len() && item(ui, "Move Down", None) { moved = Some((n, n + 1)); }
                        split(ui);
                        if item(ui, "Remove from Sidebar", None) { away = Some(f.clone()); }
                    });
                }
                if all.is_empty() && link_row(ui, "Add a folder…") { self.ask_folder(); }
                if let Some((a, b)) = moved { self.library.folders.swap(a, b); self.keep_folders(); }
                if let Some(f) = away { self.library.folders.retain(|x| *x != f); self.keep_folders(); if self.library.place == Place::Folder(f) { let p = self.first_place(); self.go(p); } }
                if !self.hub.repos.is_empty() {
                    heading(ui, "GitHub");
                    for r in self.hub.repos.clone() {
                        let a = side_row(ui, Icon::Cloud, &r.name, now == Some(Place::Repo(r.clone()))).on_hover_text(format!("{}/{}", r.owner, r.name));
                        if a.clicked() { self.go(Place::Repo(r.clone())); }
                        Popup::context_menu(&a).show(|ui| { if item(ui, "Show on GitHub", None) { os::open(&r.page()); } if item(ui, "Remove from Sidebar", None) { self.remove_repo(&r); } });
                    }
                }
            });
        });
    }
    pub fn first_place(&self) -> Place { self.library.folders.first().cloned().map_or(Place::Recent, Place::Folder) }

    // ---- what is in the chosen place

    pub fn shelf_title(&self) -> (String, String) {
        let here = self.library.here();
        let n = |n: usize| if n == 0 { String::new() } else { some(n, "splat") };
        match &here {
            Place::Repo(r) => (r.name.clone(), self.hub.lists.get(&r.id()).map_or(String::new(), |l| n(l.0.len()))),
            p => (if let Place::Folder(f) = p { name(f) } else { "Recents".into() }, self.library.read.as_ref().filter(|r| r.0 == here).map_or(String::new(), |r| n(r.1.splats.len()))),
        }
    }
    pub fn sort_button(&mut self, ui: &mut Ui) {
        let [a] = rounds(ui, [(Icon::Sort, "Sort by", true)]);
        let now = self.keep.text("order").unwrap_or("Name").to_string();
        Popup::menu(&a).show(|ui| for o in ["Name", "Date Modified", "Size"] { if item(ui, o, Some(o == now)) { self.keep.set("order", o); } });
    }
    pub fn shelf(&mut self, ui: &mut Ui) {
        let here = self.library.here();
        if self.library.asked.as_ref() != Some(&(here.clone(), self.library.looks)) {
            self.library.asked = Some((here.clone(), self.library.looks));
            let (p, r, no) = (here.clone(), self.library.recent.clone(), self.library.looks);
            self.post.after(move || { let s = read(&p, &r); (p, s) }, move |a, _, (p, s)| if a.library.asked == Some((p.clone(), no)) {
                let recent = p == Place::Recent;
                a.library.read = Some((p, s));
                if recent { let n = a.library.recent.len(); a.library.recent.retain(|f| f.exists()); if a.library.recent.len() != n { let v = texts(&a.library.recent); a.keep.set("recent", v); } }
            });
        }
        let Some((p, s)) = &self.library.read else { return };
        if *p != here { return; }
        let find = self.library.search.to_lowercase();
        let good = |n: &str| find.is_empty() || n.to_lowercase().contains(&find);
        let folders: Vec<_> = s.folders.iter().filter(|f| good(&name(&f.0))).cloned().collect();
        let mut splats: Vec<_> = s.splats.iter().filter(|s| good(&stem(&s.path))).cloned().collect();
        let (bare, missing) = (s.splats.is_empty() && s.folders.is_empty(), s.missing);
        if here != Place::Recent { match self.keep.text("order") { Some("Date Modified") => splats.sort_by(|a, b| b.date.cmp(&a.date)), Some("Size") => splats.sort_by(|a, b| b.size.cmp(&a.size)), _ => splats.sort_by(|a, b| crate::base::order(&stem(&a.path), &stem(&b.path))) } }
        if bare {
            match &here {
                Place::Folder(f) if missing => nothing(ui, Icon::Disk, &format!("“{}” Isn’t Available", name(f)), "Connect the disk it’s on, or check that it hasn’t been moved.", |_| {}),
                Place::Folder(f) => nothing(ui, Icon::Folder, "No Splats", "Splats you put in this folder appear here.", |ui| { if button(ui, "New Splat from Video…", Kind::Main, true) { self.maker.showing = true; } if button(ui, "Open in Explorer", Kind::Plain, true) { os::open(&text(f)); } }),
                _ if self.library.folders.is_empty() => nothing(ui, Icon::Folder, "Welcome", "Add the folder your splats are in, or make one from a video.", |ui| { if button(ui, "Add Folder…", Kind::Main, true) { self.ask_folder(); } if button(ui, "New Splat from Video…", Kind::Plain, true) { self.maker.showing = true; } }),
                _ => nothing(ui, Icon::Clock, "No Recent Splats", "Splats you open appear here.", |_| {}),
            }
            return;
        }
        if folders.is_empty() && splats.is_empty() { return nothing(ui, Icon::Search, &format!("No Results for “{}”", self.library.search), "Check the spelling, or try another search.", |_| {}); }
        self.keys(ui, &splats);
        let on = folders.len();
        self.grid(ui, on + splats.len(), |a, ui, n, r| if n < on { a.folder_tile(ui, r, &folders[n].0, folders[n].1) } else { a.splat_tile(ui, r, &splats[n - on], None) });
        if let Some(f) = self.library.selected.clone() && let Some(f) = splats.iter().find(|s| s.path == f) && ui.input(|i| i.key_pressed(Key::F2)) && !ui.ctx().egui_wants_keyboard_input() { self.rename_sheet(&f.path); }
    }
    fn keys(&mut self, ui: &Ui, s: &[Splat]) {
        if ui.ctx().egui_wants_keyboard_input() || self.sheet.is_some() || s.is_empty() { return; }
        let at = self.library.selected.as_ref().and_then(|f| s.iter().position(|x| x.path == *f));
        let by = ui.input(|i| i.key_pressed(Key::ArrowRight) as i32 - i.key_pressed(Key::ArrowLeft) as i32 + self.library.across as i32 * (i.key_pressed(Key::ArrowDown) as i32 - i.key_pressed(Key::ArrowUp) as i32));
        if by != 0 { let to = at.map_or(0, |i| i as i32 + by); if (0..s.len() as i32).contains(&to) { self.library.selected = Some(s[to as usize].path.clone()); self.library.reveal = true; } }
        if ui.input(|i| i.key_pressed(Key::Enter)) && let Some(i) = at { self.open(&s[i].path.clone()); }
    }
    /// Tiles in rows. Only those in sight are drawn.
    pub fn grid(&mut self, ui: &mut Ui, all: usize, mut tile: impl FnMut(&mut App, &mut Ui, usize, Rect)) {
        self.covers.tick();
        ScrollArea::vertical().id_salt(("shelf", match self.library.here() { Place::Recent => "recent".into(), Place::Folder(f) => text(&f), Place::Repo(r) => r.id() })).auto_shrink(false).show_viewport(ui, |ui, view| {
            let wide = ui.available_width() - 48.0;
            let across = (((wide + 24.0) / 284.0) as usize).max(1);
            self.library.across = across;
            let w = ((wide - 24.0 * (across as f32 - 1.0)) / across as f32).min(460.0);
            let row = w / 1.6 + 8.0 + 40.0 + 24.0;
            let at = ui.max_rect().min + vec2(24.0, 6.0);
            ui.set_height(6.0 + all.div_ceil(across) as f32 * row + 60.0);
            let back = ui.interact(ui.max_rect(), ui.scope_id().with("back"), Sense::click());
            if back.clicked() { self.library.selected = None; }
            for n in 0..all {
                let (x, y) = (n % across, n / across);
                let top = 6.0 + y as f32 * row;
                let r = Rect::from_min_size(at + vec2(x as f32 * (w + 24.0), y as f32 * row), vec2(w, row - 24.0));
                if top + row < view.top() - 200.0 || top > view.bottom() + 200.0 { if !self.library.reveal { continue; } }
                tile(self, ui, n, r);
            }
            self.library.reveal = false;
        });
    }
    fn folder_tile(&mut self, ui: &mut Ui, r: Rect, f: &Path, n: usize) {
        let s = look::of(ui);
        let a = ui.interact(r, ui.scope_id().with(f), Sense::click());
        let top = Rect::from_min_size(r.min, vec2(r.width(), r.width() / 1.6));
        ui.painter().rect_filled(top, 14.0, if a.hovered() { s.over } else { s.fill });
        icon(ui.painter(), Icon::Folder, top.center(), top.height() * 0.42, s.tint);
        caption(ui, r, &name(f), &some(n, "splat"));
        a.widget_info(|| WidgetInfo::labeled(Role::Button, true, name(f)));
        if a.clicked() || a.double_clicked() { self.library.path.push(Step::Folder(f.into())); self.library.search.clear(); self.library.selected = None; }
        Popup::context_menu(&a).show(|ui| { if item(ui, "Show in Explorer", None) { os::show(f); } if item(ui, "Add to Sidebar", None) { self.add_folder(f); } });
    }
    pub fn splat_tile(&mut self, ui: &mut Ui, r: Rect, v: &Splat, note: Option<&str>) {
        self.want_cover(&v.path);
        let s = look::of(ui);
        let a = ui.interact(r, ui.scope_id().with(&v.path), Sense::click());
        let top = Rect::from_min_size(r.min, vec2(r.width(), r.width() / 1.6));
        let chosen = self.library.selected.as_ref() == Some(&v.path);
        if chosen && self.library.reveal { ui.scroll_to_rect(r.expand(12.0), None); }
        // the pointer turns it, and it goes back when the pointer leaves
        let over = a.hovered().then(|| ui.input(|i| i.pointer.hover_pos())).flatten().filter(|p| top.contains(*p));
        if let Some(p) = over { self.turn_cover(&v.path, (p.x - top.left()) / top.width()); } else if self.covers.turn.as_ref().is_some_and(|t| t.file == v.path) { self.settle_cover(ui.ctx()); }
        let turned = self.turned(&v.path, ui.ctx());
        ui.painter().rect_filled(top, 14.0, s.fill);
        let (mut detail, all) = (" ".to_string(), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)));
        if let Some(c) = self.covers.get(&v.path) {
            match (&c.picture, turned) {
                (_, Some(t)) => { ui.painter().add(epaint::RectShape::filled(top, 14.0, Color32::WHITE).with_texture(t, all)); }
                (Some(p), _) => { ui.painter().add(epaint::RectShape::filled(top, 14.0, Color32::WHITE).with_texture(p.id(), all)); }
                _ if c.failed => icon(ui.painter(), Icon::Warning, top.center(), 34.0, s.faint),
                _ => Spinner::new().color(s.soft).paint_at(ui, Rect::from_center_size(top.center(), vec2(18.0, 18.0))),
            }
            if c.failed { detail = "This file can’t be read".into() } else if let Some(n) = c.splats { detail = splats(n) }
        }
        if chosen { ui.painter().rect_stroke(top.expand(3.0), 17.0, Stroke::new(3.0, s.tint), StrokeKind::Middle); }
        caption(ui, r, &stem(&v.path), note.unwrap_or(&detail));
        a.widget_info(|| WidgetInfo::selected(Role::Button, true, chosen, stem(&v.path)));
        if a.double_clicked() { self.open(&v.path); } else if a.clicked() { self.library.selected = Some(v.path.clone()); }
        Popup::context_menu(&a).show(|ui| {
            if item(ui, "Open", None) { self.open(&v.path); }
            split(ui);
            if item(ui, "Rename…", None) { self.rename_sheet(&v.path); }
            if item(ui, "Show in Explorer", None) { os::show(&v.path); }
        });
    }
}
pub fn caption(ui: &Ui, r: Rect, name: &str, more: &str) {
    let s = look::of(ui);
    let (at, w) = (r.left_top() + vec2(2.0, r.width() / 1.6 + 8.0), r.width() - 4.0);
    ui.painter().galley(at, fit(ui, name, bold(14.0), s.text, w), s.text);
    ui.painter().galley(at + vec2(0.0, 20.0), fit(ui, more, plain(12.5), s.soft, w), s.soft);
}
fn heading(ui: &mut Ui, t: &str) { ui.add_space(12.0); let s = look::of(ui); let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover()); ui.painter().text(r.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, t, bold(12.0), s.soft); }
fn link_row(ui: &mut Ui, t: &str) -> bool { ui.add_space(4.0); ui.horizontal(|ui| { ui.add_space(10.0); link(ui, t) }).inner }
fn side_row(ui: &mut Ui, i: Icon, t: &str, on: bool) -> Response {
    let s = look::of(ui);
    let (r, a) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    if on { ui.painter().rect_filled(r, 8.0, s.tint); } else if a.hovered() || a.has_focus() { ui.painter().rect_filled(r, 8.0, s.fill); }
    let c = if on { Color32::WHITE } else { s.text };
    icon(ui.painter(), i, r.left_center() + vec2(19.0, 0.0), 17.0, if on { c } else { s.tint });
    let g = fit(ui, t, plain(13.5), c, r.width() - 44.0);
    ui.painter().galley(pos2(r.left() + 36.0, r.center().y - g.size().y / 2.0), g, c);
    a.widget_info(|| WidgetInfo::selected(Role::MenuItemRadio, true, on, t));
    a
}
