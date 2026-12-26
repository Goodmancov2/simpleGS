//! Making splats out of videos: on this PC, on another computer at home, or ready for Google Colab. One at a time.
use crate::{App, base::*, library::{self, FILMS, KINDS}, look::{self, *}, os, paired::{GONE, Paired}, tools::{self, Level}};
use egui::*;
use serde_json::{Value, json};
use std::{collections::HashMap, path::{Path, PathBuf}, time::{Duration, Instant}};

const NOTEBOOK: &str = "https://colab.research.google.com/github/Goodmancov2/simpleGS/blob/main/colab/simpleGS.ipynb";
const PLACES: [(&str, &str); 3] = [("here", "This PC"), ("other", "Another Computer"), ("colab", "Google Colab")];
/// The name, how many photos to take at most, how wide, and what it is for.
const QUALITY: [(&str, &str, u32, u32, &str); 3] = [
    ("quick", "Quick", 160, 1280, "A first look, to see if the video works."),
    ("good", "Good", 220, 1600, "Sharp, and the one to use most of the time. Takes about three times as long as Quick."),
    ("best", "Best", 300, 1920, "The most detail. Best left to a computer with an NVIDIA card, or overnight."),
];

#[derive(Clone)]
struct Job { name: String, videos: Vec<PathBuf>, quality: usize, place: String, folder: PathBuf, /// once the photos are chosen: which of them belong to one video
    clips: Option<Value>, /// the other computer's name for it, once it has everything
    remote: Option<String> }
#[derive(Clone, PartialEq)]
enum Stage { None, Working, Failed(String), Done(PathBuf), Colab(PathBuf) }

pub struct Maker {
    stage: Stage, job: Option<Job>, part: f32, say: String, left: Option<u64>, halt: Halt,
    /// the window shows the creator instead of the viewer
    pub showing: bool,
    // what has been filled in for the next one; it stays while the viewer is looked at
    videos: Vec<PathBuf>, name: String, folder: Option<PathBuf>, films: HashMap<PathBuf, Film>, pair: Option<Paired>, address: String, code: String, problem: Option<String>, pairing: bool,
}
#[derive(Default)]
struct Film { asked: bool, seconds: Option<f64>, picture: Option<TextureHandle>, trouble: bool }

impl Job {
    fn save(&self, work: &Path) { let _ = write(&work.join("job.json"), json!({"name": self.name, "videos": texts(&self.videos), "quality": self.quality, "place": self.place, "folder": text(&self.folder), "clips": self.clips, "remote": self.remote}).to_string().as_bytes()); }
    fn load(work: &Path) -> Option<Job> {
        let v: Value = serde_json::from_slice(&std::fs::read(work.join("job.json")).ok()?).ok()?;
        Some(Job { name: v["name"].as_str()?.into(), videos: v["videos"].as_array()?.iter().filter_map(|p| p.as_str().map(PathBuf::from)).collect(), quality: (v["quality"].as_u64()? as usize).min(2), place: v["place"].as_str()?.into(), folder: v["folder"].as_str()?.into(), clips: v.get("clips").filter(|c| !c.is_null()).cloned(), remote: v["remote"].as_str().map(String::from) })
    }
}
/// Where the photos and the half-made splat are. Beside the tools, which may be on another disk.
fn work(k: &Keep) -> PathBuf { tools::own_home(k).join("work") }

impl Maker {
    pub fn load(k: &Keep) -> Maker {
        // one that was stopped by closing the app can go on
        let job = Job::load(&work(k));
        Maker { stage: if job.is_some() { Stage::Failed("It was stopped before it was finished.".into()) } else { Stage::None }, job, part: 0.0, say: String::new(), left: None, halt: Halt::default(), showing: false, videos: vec![], name: String::new(), folder: None, films: HashMap::new(), pair: Paired::now(), address: String::new(), code: String::new(), problem: None, pairing: false }
    }
    pub fn busy(&self) -> bool { self.stage == Stage::Working }
}

/// Everything from the videos to the file that is wanted. On a thread of its own.
fn make(j: &mut Job, home: &Path, work: &Path, halt: &Halt, tell: &dyn Fn(f64, &str, Option<u64>)) -> Try<Stage> {
    let photos = work.join("photos");
    let first = if j.place == "here" { 0.04 } else { 0.1 };
    let q = QUALITY[j.quality];
    let words = |v: &[&str]| v.iter().map(|s| s.into()).collect::<Vec<std::ffi::OsString>>();
    let go = |script: &str, w: Vec<std::ffi::OsString>, a: f64, b: f64, own: Option<&str>| tools::run(home, script, &w.iter().map(|x| x.as_os_str()).collect::<Vec<_>>(), halt, |v| if let Some(p) = v["part"].as_f64() { tell(a + (b - a) * p, own.or(v["say"].as_str()).unwrap_or(""), v["left"].as_f64().map(|x| x as u64)) });
    if !j.folder.is_dir() { return Err(format!("“{}” isn’t available. Connect the disk it’s on.", name(&j.folder))); }
    if j.clips.is_none() {
        tell(0.0, "Choosing the sharpest photos", None);
        for v in &j.videos { if !v.is_file() { return Err(format!("“{}” isn’t there any more, or can’t be opened.", name(v))); } }
        let _ = std::fs::remove_dir_all(&photos);
        let mut w = words(&["--count", &q.2.to_string(), "--side", &q.3.to_string(), "--"]);
        w.push(photos.clone().into()); w.extend(j.videos.iter().map(|v| v.clone().into()));
        j.clips = Some(go("frames.py", w, 0.0, first, Some("Choosing the sharpest photos"))?["done"].clone());
        j.save(work);
    }
    let clips = j.clips.as_ref().unwrap().to_string();
    let make = |out: &Path, more: &[&str]| { let mut w: Vec<std::ffi::OsString> = vec![photos.clone().into(), out.into()]; w.extend(words(&["--quality", q.0, "--clips", &clips, "--work"])); w.push(work.into()); w.extend(words(more)); w };
    match j.place.as_str() {
        "here" => { let out = free(&j.folder, &j.name, "ply"); go("make.py", make(&out, &[]), first, 1.0, None)?; Ok(Stage::Done(out)) }
        "colab" => {
            go("make.py", make(&work.join("unused.ply"), &["--only-cameras"]), first, 0.95, None)?;
            tell(0.95, "Packing it for Colab", None);
            let (set, part) = (work.join("dataset"), work.join("pack.zip"));
            write(&set.join("splat.json"), json!({"name": j.name, "quality": q.0}).to_string().as_bytes()).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_file(&part);
            let tar = std::env::var("SystemRoot").map(|r| format!("{r}\\System32\\tar.exe")).unwrap_or("/usr/bin/tar".into());
            let what: Vec<_> = std::fs::read_dir(&set).map_err(|e| e.to_string())?.flatten().map(|e| e.file_name()).collect();
            if !quiet(tar).arg("-a").arg("-cf").arg(&part).arg("-C").arg(&set).args(what).status().is_ok_and(|s| s.success()) { return Err("The file for Colab couldn’t be packed. Check that there’s room on the disk.".into()); }
            let out = free(&j.folder, &format!("{} for Colab", j.name), "zip");
            std::fs::rename(&part, &out).or_else(|_| std::fs::copy(&part, &out).map(|_| ())).map_err(|_| "The file for Colab couldn’t be saved. Check that there’s room on the disk.")?;
            Ok(Stage::Colab(out))
        }
        _ => {
            let pair = Paired::now().ok_or("Enter the other computer’s address and code first.")?;
            if j.remote.is_none() {
                let mut all: Vec<_> = std::fs::read_dir(&photos).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).filter(|p| kind(p) == "jpg").collect();
                all.sort();
                let id = pair.new_job(&j.name, q.0, j.clips.as_ref().unwrap())?;
                let send = || -> Try<()> {
                    for (n, f) in all.iter().enumerate() {
                        if halt.stopped() { return Err("Stopped".into()); }
                        tell(first + 0.05 * n as f64 / all.len() as f64, &format!("Sending the photos to {}", pair.name), None);
                        pair.send(f, &id)?;
                    }
                    pair.start(&id)
                };
                if let Err(e) = send() { pair.drop_job(&id); return Err(e); }
                j.remote = Some(id); j.save(work);
            } else { let _ = pair.start(j.remote.as_ref().unwrap()); } // does nothing if it is at work already
            let (id, from) = (j.remote.clone().unwrap(), first + 0.05);
            let (mut lost, mut at): (Option<Instant>, f64) = (None, from);
            loop {
                if halt.stopped() { pair.drop_job(&id); return Err("Stopped".into()); }
                let s = match pair.state(&id) {
                    Ok(s) => { lost = None; s }
                    Err(e) if e == GONE => { j.remote = None; j.save(work); return Err(e); }
                    Err(e) => {
                        // it goes on working there while this PC can't reach it
                        if lost.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(600) { return Err(e); }
                        tell(at, &format!("Waiting for {} to answer", pair.name), None);
                        for _ in 0..50 { if halt.stopped() { break; } std::thread::sleep(Duration::from_millis(100)); }
                        continue;
                    }
                };
                match s["state"].as_str().unwrap_or("") {
                    "done" => {
                        let half = work.join("splat.ply");
                        let out = free(&j.folder, &j.name, "ply");
                        pair.fetch(&id, s["sha256"].as_str().unwrap_or(""), &half, halt, |p| tell(0.95 + 0.05 * p, "Fetching the splat", None))?;
                        if std::fs::rename(&half, &out).is_err() { let part = out.with_extension("part"); std::fs::copy(&half, &part).and_then(|_| std::fs::rename(&part, &out)).map_err(|_| "The splat couldn’t be saved. Check that there’s room on the disk.")?; }
                        pair.drop_job(&id);
                        return Ok(Stage::Done(out));
                    }
                    "failed" => return Err(s["say"].as_str().unwrap_or("The other computer stopped.").into()),
                    _ => { at = from + (0.95 - from) * s["part"].as_f64().unwrap_or(0.0); tell(at, s["say"].as_str().unwrap_or("Working"), s["left"].as_f64().map(|x| x as u64)); }
                }
                for _ in 0..20 { if halt.stopped() { break; } std::thread::sleep(Duration::from_millis(100)); }
            }
        }
    }
}

impl App {
    fn need(&self) -> Level { match self.keep.text("made on") { Some("other") => Level::Photos, Some("colab") => Level::Cameras, _ => Level::All } }
    /// Shows these videos in the creator, and finds out about them when the tools for it are there.
    pub fn film(&mut self, all: Vec<PathBuf>) {
        let m = &mut self.maker;
        if !all.is_empty() { m.showing = true; }
        for v in all { if library::is_film(&v) && !m.videos.contains(&v) { m.videos.push(v); } }
        if m.name.is_empty() && let Some(v) = m.videos.first() { m.name = stem(v); }
        if !self.tools_ready(Level::Photos) { return; }
        let home = self.tools_home();
        for v in self.maker.videos.clone() {
            let f = self.maker.films.entry(v.clone()).or_default();
            if f.asked { continue; }
            f.asked = true;
            let (home, w) = (home.clone(), v.clone());
            self.post.after(move || {
                let to = std::env::temp_dir().join(format!("splat-viewer-{}-{:p}.jpg", std::process::id(), &w));
                let r = tools::run(&home, "frames.py", &["--look".as_ref(), to.as_os_str(), w.as_os_str()], &Halt::default(), |_| {});
                let i = image::open(&to).ok().map(|i| i.to_rgb8()).map(|i| ColorImage::from_rgb([i.width() as usize, i.height() as usize], &i));
                let _ = std::fs::remove_file(&to);
                (r.map(|r| r["seconds"].as_f64()), i)
            }, move |a, c, (r, i)| { let f = a.maker.films.entry(v).or_default(); match r { Ok(s) => f.seconds = s, Err(_) => f.trouble = true } f.picture = i.map(|i| c.load_texture("film", i, TextureOptions::LINEAR)); });
        }
    }
    fn begin(&mut self, j: Job) { let w = work(&self.keep); let _ = std::fs::remove_dir_all(&w); j.save(&w); self.maker.job = Some(j); self.go_on(); }
    /// The other computer went on while the app was closed.
    pub fn collect(&mut self) { if self.maker.job.as_ref().is_some_and(|j| j.remote.is_some()) { self.go_on(); } }
    /// Goes on from the last step that was finished.
    fn go_on(&mut self) {
        let Some(mut j) = self.maker.job.clone() else { return };
        if self.maker.busy() { return; }
        let (home, work, halt, post) = (self.tools_home(), work(&self.keep), Halt::default(), self.post.clone());
        let need = match j.place.as_str() { "other" => Level::Photos, "colab" => Level::Cameras, _ => Level::All };
        if !self.tools_ready(need) { self.maker.stage = Stage::Failed("The tools for this aren’t installed on this PC yet. Install them in Settings, then try again.".into()); return; }
        let m = &mut self.maker;
        (m.stage, m.part, m.say, m.left, m.halt) = (Stage::Working, 0.0, "Starting".into(), None, halt.clone());
        std::thread::spawn(move || {
            os::stay_awake(true);
            let p = post.clone();
            let r = make(&mut j, &home, &work, &halt, &move |part, say, left| { let say = say.to_string(); p.tell(move |a, _| if a.maker.busy() { (a.maker.part, a.maker.say, a.maker.left) = (part as f32, say, left); }); });
            os::stay_awake(false);
            if r.is_ok() || halt.stopped() { let _ = std::fs::remove_dir_all(&work); }
            post.tell(move |a, _| {
                a.maker.job = Some(j);
                a.maker.stage = match r { Ok(s) => s, Err(_) if halt.stopped() => { a.maker.job = None; Stage::None } Err(t) => Stage::Failed(t) };
                if let Stage::Done(f) = &a.maker.stage.clone() { a.library.look(); a.want_cover(f); }
                if !a.maker.busy() && a.maker.job.is_some() { a.attention = true; }
            });
        });
    }
    /// Clears a finished or failed one away.
    fn forget(&mut self) {
        if self.maker.busy() { return; }
        if let Stage::Failed(_) = self.maker.stage {
            if let (Some(id), Some(p)) = (self.maker.job.as_ref().and_then(|j| j.remote.clone()), Paired::now()) { std::thread::spawn(move || p.drop_job(&id)); }
            let _ = std::fs::remove_dir_all(work(&self.keep));
        }
        (self.maker.stage, self.maker.job) = (Stage::None, None);
    }

    // ---- what it looks like

    pub fn creator(&mut self, ui: &mut Ui) {
        let wide = 560.0_f32.min(ui.available_width() - 40.0);
        if self.maker.stage != Stage::None { return self.going(ui, 480.0_f32.min(wide)); }
        let foot = 68.0;
        let r = ui.max_rect();
        let top = Rect::from_min_max(r.min, pos2(r.right(), r.bottom() - foot));
        ui.scope_builder(UiBuilder::new().max_rect(top), |ui| ScrollArea::vertical().auto_shrink(false).show(ui, |ui| ui.horizontal(|ui| {
            ui.add_space(((ui.available_width() - wide) / 2.0).max(0.0));
            ui.vertical(|ui| { ui.set_width(wide); self.choices(ui); });
        })));
        let place = self.keep.text("made on").unwrap_or("here").to_string();
        let ready = !self.maker.videos.is_empty() && !clean(&self.maker.name).is_empty() && self.maker.folder.is_some() && (place != "other" || self.maker.pair.is_some()) && self.tools_ready(self.need());
        let b = Rect::from_center_size(pos2(r.center().x, r.bottom() - foot / 2.0), vec2(170.0, 38.0));
        ui.scope_builder(UiBuilder::new().max_rect(b), |ui| if button_wide(ui, "Make Splat", Kind::Main, ready, 170.0, 38.0).clicked() {
            let j = Job { name: clean(&self.maker.name), videos: std::mem::take(&mut self.maker.videos), quality: self.quality(), place, folder: self.maker.folder.clone().unwrap(), clips: None, remote: None };
            self.maker.name.clear();
            self.begin(j);
        });
    }
    fn quality(&self) -> usize { self.keep.text("quality").and_then(|q| QUALITY.iter().position(|x| x.0 == q)).unwrap_or(1) }
    fn choose_films(&mut self) { self.ask(|d| d.set_title("Choose a video").add_filter("Videos", &FILMS).pick_files(), |a, _, v| a.film(v)); }
    fn choices(&mut self, ui: &mut Ui) {
        ui.add_space(4.0);
        card(ui, "", |ui, c| {
            if self.maker.videos.is_empty() {
                let a = c.free(ui, |ui| {
                    let s = look::of(ui);
                    let (r, a) = ui.allocate_exact_size(vec2(ui.available_width(), 112.0), Sense::click());
                    if a.hovered() || a.has_focus() { ui.painter().rect_filled(r, 9.0, s.fill); }
                    icon(ui.painter(), Icon::Video, r.center_top() + vec2(0.0, 32.0), 38.0, s.soft);
                    ui.painter().text(r.center_top() + vec2(0.0, 68.0), Align2::CENTER_CENTER, "Choose a video, or drop one here", bold(13.5), s.text);
                    ui.painter().text(r.center_top() + vec2(0.0, 90.0), Align2::CENTER_CENTER, "Walk slowly all the way round, and keep what you’re filming in view.", plain(12.5), s.soft);
                    a.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Choose a video"));
                    a
                });
                if a.clicked() { self.choose_films(); }
            } else {
                let mut away = None;
                for v in &self.maker.videos {
                    let f = self.maker.films.get(v);
                    c.free(ui, |ui| ui.horizontal(|ui| {
                        let s = look::of(ui);
                        let (r, _) = ui.allocate_exact_size(vec2(64.0, 40.0), Sense::hover());
                        ui.painter().rect_filled(r, 6.0, s.fill);
                        if let Some(p) = f.and_then(|f| f.picture.as_ref()) {
                            let (a, b) = (p.resolution_vec2().x / p.resolution_vec2().y, 1.6);
                            let part = if a > b { vec2(b / a, 1.0) } else { vec2(1.0, a / b) };
                            ui.painter().add(epaint::RectShape::filled(r, 6.0, Color32::WHITE).with_texture(p.id(), Rect::from_center_size(pos2(0.5, 0.5), part)));
                        } else { icon(ui.painter(), Icon::Video, r.center(), 20.0, s.faint); }
                        let g = fit(ui, &name(v), plain(13.5), s.text, ui.available_width() - 44.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.add_space(2.0);
                            ui.label(g);
                            if f.is_some_and(|f| f.trouble) { red(ui, "This video can’t be read"); } else { soft(ui, f.and_then(|f| f.seconds).map(clock).unwrap_or(" ".into())); }
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| if small(ui, Icon::Remove, "Don’t use this video") { away = Some(v.clone()); });
                    }));
                }
                if let Some(v) = away { self.maker.videos.retain(|x| *x != v); if self.maker.videos.is_empty() { self.maker.name.clear(); } }
                if c.free(ui, |ui| link(ui, "Add another video…")) { self.choose_films(); }
            }
        });
        let folders = self.library.folders.clone();
        if self.maker.folder.as_ref().is_none_or(|f| !folders.contains(f)) { self.maker.folder = match &self.library.place { library::Place::Folder(f) => Some(f.clone()), _ => folders.first().cloned() }; }
        card(ui, "", |ui, c| {
            c.row(ui, "Name", "", |ui| field(ui, &mut self.maker.name, "Name", 280.0));
            c.row(ui, "Save In", "", |ui| if folders.is_empty() { if button(ui, "Add a Folder…", Kind::Plain, true) { self.ask(|d| d.set_title("Choose where to keep your splats").pick_folder(), |a, _, p| { let v = a.maker.showing; a.add_folder(&p); a.maker.showing = v; }); } } else {
                let now = self.maker.folder.clone();
                choice(ui, &now.as_deref().map(name).unwrap_or_default(), 240.0, |ui| for f in &folders { if item(ui, &name(f), Some(now.as_ref() == Some(f))) { self.maker.folder = Some(f.clone()); } });
            });
            let q = self.quality();
            c.row(ui, "Quality", "", |ui| if let Some(n) = segments(ui, &QUALITY.map(|q| q.1), q, 84.0, false) { self.keep.set("quality", QUALITY[n].0); });
            c.free(ui, |ui| soft(ui, QUALITY[q].4));
        });
        let place = self.keep.text("made on").unwrap_or("here").to_string();
        card(ui, "", |ui, c| {
            c.row(ui, "Make It On", "", |ui| { let now = PLACES.iter().find(|p| p.0 == place).map_or("This PC", |p| p.1); choice(ui, now, 200.0, |ui| for (k, t) in PLACES { if item(ui, t, Some(t == now)) { self.keep.set("made on", k); } }); });
            match place.as_str() {
                "other" => { self.pair_rows(ui, c); if !self.tools_ready(Level::Photos) { self.tools_row(ui, c, Level::Photos); } }
                "colab" => { c.free(ui, |ui| soft(ui, "Google’s computers do the training, with your own Google account. This PC works out where the camera was, then packs one file for you to upload.")); self.tools_row(ui, c, Level::Cameras); }
                _ => self.tools_row(ui, c, Level::All),
            }
        });
    }
    /// The computer that is paired, or the fields to pair one.
    fn pair_rows(&mut self, ui: &mut Ui, c: &mut Card) {
        if let Some(p) = self.maker.pair.clone() {
            let more = if p.card.is_empty() { p.address.clone() } else { format!("{}, {}", p.card, p.address) };
            if c.row(ui, &p.name, &more, |ui| button(ui, "Forget", Kind::Plain, true)) { Paired::forget(); self.maker.pair = None; }
            return;
        }
        if c.row(ui, "Run Splat Helper on the other computer", "It works on Windows and Mac, and shows the address and code to enter here.", |ui| link(ui, "Set It Up")) { os::open(crate::GUIDE); }
        let m = &mut self.maker;
        let mut go = c.row(ui, "Address", "", |ui| { let r = field(ui, &mut m.address, "192.168.1.20:8771", 230.0); entered(ui, &r) });
        go |= c.row(ui, "Code", "", |ui| { let r = field(ui, &mut m.code, "ABCD-EFGH-JKMN", 230.0); entered(ui, &r) });
        let on = !m.pairing && !m.address.is_empty() && !m.code.is_empty();
        go |= c.row(ui, "", "", |ui| { let b = button(ui, "Connect", Kind::Main, on); if m.pairing { ui.spinner(); } else if let Some(t) = m.problem.clone() { ui.allocate_ui_with_layout(vec2(ui.available_width(), 28.0), Layout::left_to_right(Align::Center), |ui| red(ui, t)); } b });
        if go && on {
            (m.pairing, m.problem) = (true, None);
            let (a, k) = (m.address.clone(), m.code.clone());
            self.post.after(move || Paired::pair(&a, &k), |a, _, r| { a.maker.pairing = false; match r { Ok(p) => { a.maker.pair = Some(p); a.maker.code.clear(); } Err(t) => a.maker.problem = Some(t) } });
        }
    }
    /// How it is going, and what to do when it has ended.
    fn going(&mut self, ui: &mut Ui, wide: f32) {
        let id = ui.scope_id().with("going");
        let tall: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(180.0);
        let r = Rect::from_center_size(ui.max_rect().center() - vec2(0.0, 20.0), vec2(wide, tall));
        let s = look::of(ui);
        let title_ = self.maker.job.as_ref().map(|j| j.name.clone()).unwrap_or_default();
        let out = ui.scope_builder(UiBuilder::new().max_rect(r), |ui| Frame::new().fill(s.card).corner_radius(20).inner_margin(24).show(ui, |ui| {
            ui.set_width(wide - 48.0);
            ui.spacing_mut().item_spacing.y = 12.0;
            match self.maker.stage.clone() {
                Stage::None => {}
                Stage::Working => {
                    title(ui, format!("Making “{title_}”"));
                    bar(ui, self.maker.part);
                    ui.horizontal(|ui| { let l = self.maker.left.map(left).unwrap_or_default(); let g = fit(ui, &self.maker.say, plain(12.5), s.soft, ui.available_width() - 170.0); ui.label(g); ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(l).color(s.soft).size(12.5))); });
                    soft(ui, if self.maker.job.as_ref().is_some_and(|j| j.place == "other") { "You can go back to Viewer meanwhile. The other computer does the work, but leave Splat Viewer open to collect the splat." } else { "You can go back to Viewer meanwhile. Leave Splat Viewer open until it’s finished." });
                    if button(ui, "Stop", Kind::Red, !self.maker.halt.stopped()) { self.maker.halt.stop(); (self.maker.say, self.maker.left) = ("Stopping".into(), None); }
                }
                Stage::Failed(t) => {
                    title(ui, format!("“{title_}” isn’t finished"));
                    ui.add(Label::new(RichText::new(t).color(s.soft)).wrap());
                    ui.horizontal(|ui| { if button(ui, "Discard", Kind::Red, true) { self.forget(); } ui.with_layout(Layout::right_to_left(Align::Center), |ui| if button(ui, "Try Again", Kind::Main, true) { self.go_on(); }); });
                }
                Stage::Done(f) => {
                    title(ui, format!("“{}” is ready", stem(&f)));
                    soft(ui, format!("It’s in {}.", name(&above(&f))));
                    ends(ui, |ui| { if button(ui, "Open", Kind::Main, true) { self.forget(); self.open(&f); } if button(ui, "Make Another", Kind::Plain, true) { self.forget(); } });
                }
                Stage::Colab(f) => {
                    title(ui, "Ready for Google Colab");
                    let step = |ui: &mut Ui, n: usize, t: &str, b: &str| ui.horizontal(|ui| ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let go = button(ui, b, Kind::Plain, true);
                        ui.allocate_ui_with_layout(vec2(ui.available_width(), 34.0), Layout::left_to_right(Align::Center), |ui| { ui.label(RichText::new(format!("{n}.")).color(s.soft)); ui.add(Label::new(t).wrap()); });
                        go
                    }).inner).inner;
                    if step(ui, 1, "Open the notebook, then choose Runtime > Run all.", "Open Notebook") { os::open(NOTEBOOK); }
                    if step(ui, 2, &format!("When it asks for a file, give it “{}”.", name(&f)), "Show File") { os::show(&f); }
                    if step(ui, 3, "When it’s finished, the splat downloads by itself. Add it to your library.", "Add Splat…") {
                        let to = above(&f);
                        self.ask(|d| { let d = d.set_title("Choose the splat from Colab").add_filter("Splats", &KINDS); match std::env::var_os("USERPROFILE") { Some(h) => d.set_directory(PathBuf::from(h).join("Downloads")), None => d }.pick_file() }, move |a, _, p| {
                            let new = free(&to, &stem(&p), &kind(&p));
                            a.post.after(move || std::fs::copy(&p, &new).map(|_| new).map_err(|e| e.to_string()), |a, _, r| match r { Ok(f) => { a.forget(); a.open(&f); } Err(t) => a.message("The splat wasn’t added", &t) });
                        });
                    }
                    ends(ui, |ui| if button(ui, "Finished", Kind::Main, true) { self.forget(); });
                }
            }
        }));
        let now = out.inner.response.rect.height();
        if (now - tall).abs() > 0.5 { ui.data_mut(|d| d.insert_temp(id, now)); ui.ctx().request_repaint(); }
    }
    /// In the sidebar while one is being made, or waits to be looked at.
    pub fn making_row(&mut self, ui: &mut Ui) {
        if self.maker.stage == Stage::None || self.maker.showing { return; }
        let s = look::of(ui);
        let busy = self.maker.busy();
        let (r, a) = ui.allocate_exact_size(vec2(ui.available_width(), if busy { 62.0 } else { 50.0 }), Sense::click());
        ui.painter().rect_filled(r, 10.0, if a.hovered() { s.over } else { s.fill });
        let line = match &self.maker.stage { Stage::None => String::new(), Stage::Working => self.maker.left.map(left).unwrap_or(self.maker.say.clone()), Stage::Failed(_) => "Not finished. Click to see why.".into(), Stage::Done(_) => "Ready to open".into(), Stage::Colab(_) => "Ready for Google Colab".into() };
        let g = fit(ui, &self.maker.job.as_ref().map(|j| j.name.clone()).unwrap_or_default(), bold(13.0), s.text, r.width() - 20.0);
        ui.painter().galley(r.min + vec2(10.0, 8.0), g, s.text);
        let g = fit(ui, &line, plain(11.5), s.soft, r.width() - 20.0);
        ui.painter().galley(r.left_bottom() + vec2(10.0, -22.0), g, s.soft);
        if busy { let b = Rect::from_min_size(r.min + vec2(10.0, 30.0), vec2(r.width() - 20.0, 4.0)); ui.painter().rect_filled(b, 2.0, s.over); ui.painter().rect_filled(b.with_max_x(b.left() + b.width() * self.maker.part.clamp(0.02, 1.0)), 2.0, s.tint); }
        a.widget_info(|| WidgetInfo::labeled(Role::Button, true, &line));
        if a.clicked() { self.maker.showing = true; }
        ui.add_space(6.0);
    }
}
