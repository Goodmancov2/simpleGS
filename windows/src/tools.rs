//! COLMAP, PyTorch, Brush and Python, which make the splats: putting them on this PC, running them, and taking them away again.
use crate::{App, base::*, look::*, os};
use egui::*;
use serde_json::Value;
use std::{io::{BufRead, BufReader}, path::{Path, PathBuf}, process::{Child, Stdio}, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::SeqCst}}, time::Duration};

/// What has to be there for what: only picking photos, working out the cameras too, or everything.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub enum Level { None, Photos, Cameras, All }
#[derive(Default)]
pub struct Tools { going: Option<Going>, trouble: Option<String> }
struct Going { part: f32, say: String, halt: Halt }

const CODE: [(&str, &str); 8] = [("make.py", include_str!("../../maker/make.py")), ("cameras.py", include_str!("../../maker/cameras.py")), ("train.py", include_str!("../../maker/train.py")), ("grow.py", include_str!("../../maker/grow.py")), ("check.py", include_str!("../../maker/check.py")), ("parent.py", include_str!("../../maker/parent.py")), ("helper.py", include_str!("../../maker/helper.py")), ("frames.py", include_str!("../../maker/frames.py"))];
const SETUP: &str = include_str!("../../helper/windows/setup.ps1");

fn level(home: &Path) -> Level { match std::fs::read_to_string(home.join("ready")).unwrap_or_default().trim() { "1" => Level::All, "1 cameras" => Level::Cameras, "1 photos" => Level::Photos, _ => Level::None } }
/// Splat Helper on this PC has all of it already.
fn helpers() -> Option<PathBuf> { os::read(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\SplatHelper", "InstallLocation").map(|p| PathBuf::from(p).join("files")).filter(|p| level(p) == Level::All) }
fn code(to: &Path) -> std::io::Result<()> { for (n, t) in CODE { let f = to.join(n); if std::fs::read(&f).ok().as_deref() != Some(t.as_bytes()) { write(&f, t.as_bytes())?; } } Ok(()) }
/// Ends it with everything it started.
pub fn end(p: &mut Child) {
    if cfg!(windows) { let _ = quiet("taskkill").args(["/F", "/T", "/PID", &p.id().to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).status(); }
    let _ = p.kill(); let _ = p.wait();
}
/// Calls `end` as soon as it is told to stop, until the returned flag is set.
fn watch(halt: &Halt, end: impl FnOnce() + Send + 'static) -> Arc<AtomicBool> {
    let (h, done) = (halt.clone(), Arc::new(AtomicBool::new(false)));
    let d = done.clone();
    std::thread::spawn(move || { while !d.load(SeqCst) { if h.stopped() { return end(); } std::thread::sleep(Duration::from_millis(80)); } });
    done
}

/// Runs one of our own scripts and passes on every line it says. It stops, with all its tools, when told to and also when this app ends in any way.
pub fn run(home: &Path, script: &str, words: &[&std::ffi::OsStr], halt: &Halt, mut heard: impl FnMut(&Value)) -> Try<Value> {
    let scripts = local_folder().join("Maker code");
    code(&scripts).map_err(|e| e.to_string())?;
    let python = home.join(if cfg!(windows) { r"env\Scripts\python.exe" } else { "env/bin/python" });
    let mut p = quiet(python).arg("-B").arg(scripts.join(script)).arg("--with-parent").args(words).current_dir(home).env("SPLAT_TOOLS", home.join("tools")).env("PYTHONUTF8", "1")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|_| "The tools aren’t complete any more. Remove them in Settings, then install them again.")?;
    let hold = Arc::new(Mutex::new(p.stdin.take()));
    let h = hold.clone();
    let done = watch(halt, move || { h.lock().unwrap().take(); });
    let mut out = Err("It stopped before it was finished. You can try again.".to_string());
    for l in BufReader::new(p.stdout.take().unwrap()).lines().map_while(Result::ok) {
        let Ok(v) = serde_json::from_str::<Value>(&l) else { continue };
        if let Some(t) = v["trouble"].as_str() { out = Err(t.into()); } else if !v["done"].is_null() || !v["seconds"].is_null() { out = Ok(v); } else { heard(&v); }
    }
    done.store(true, SeqCst);
    hold.lock().unwrap().take();
    // its folder may be deleted next
    for _ in 0..100 { if !matches!(p.try_wait(), Ok(None)) { break; } std::thread::sleep(Duration::from_millis(50)); }
    let _ = p.kill(); let _ = p.wait();
    if halt.stopped() { Err("Stopped".into()) } else { out }
}

/// Runs setup.ps1 in `home`.
fn install(home: &Path, what: Level, halt: &Halt, mut heard: impl FnMut(f32, String)) -> Try<()> {
    if !cfg!(windows) { return Err("This only works on Windows.".into()); }
    let bad = |e: std::io::Error| format!("The folder for the tools can’t be used. {e}");
    code(&home.join("maker")).map_err(bad)?;
    std::fs::write(home.join("setup.ps1"), SETUP.replace("\r\n", "\n").replace('\n', "\r\n")).map_err(bad)?;
    let shell = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut p = quiet(shell).args(["-NoLogo", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"]).arg(home.join("setup.ps1")).args(["-Level", match what { Level::Photos => "photos", Level::Cameras => "cameras", _ => "all" }])
        .current_dir(home).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let out = p.stdout.take().unwrap();
    let p = Arc::new(Mutex::new(p));
    let q = p.clone();
    let done = watch(halt, move || end(&mut q.lock().unwrap()));
    let mut trouble = None;
    for l in BufReader::new(out).split(b'\n').map_while(Result::ok) {
        let l = String::from_utf8_lossy(&l).trim().to_string();
        if let Some(t) = l.strip_prefix("! ") { trouble = Some(t.to_string()); } else if let Some((n, t)) = l.strip_prefix('@').and_then(|l| l.split_once(' ')) { heard(n.replace(',', ".").parse().unwrap_or(0.0), t.into()); }
    }
    done.store(true, SeqCst);
    if halt.stopped() { return Err("Stopped".into()); }
    let good = p.lock().unwrap().wait().is_ok_and(|s| s.success());
    if good && level(home) >= what { Ok(()) } else { Err(trouble.unwrap_or("The tools couldn’t be installed. Try again.".into())) }
}

impl App {
    fn own_tools(&self) -> PathBuf { self.keep.text("tools folder").map(PathBuf::from).unwrap_or_else(|| local_folder().join("Maker")) }
    /// Where the tools are: ours, or those of Splat Helper if it's on this PC too.
    pub fn tools_home(&self) -> PathBuf { let own = self.own_tools(); if level(&own) == Level::All { return own; } helpers().unwrap_or(own) }
    pub fn tools_ready(&self, need: Level) -> bool { self.tools.going.is_none() && level(&self.tools_home()) >= need }
    pub fn tools_busy(&self) -> bool { self.tools.going.is_some() }
    pub fn stop_tools(&mut self) { if let Some(g) = &self.tools.going { g.halt.stop(); } }
    fn install_tools(&mut self, need: Level) {
        if self.tools_busy() { return; }
        let (home, halt, post) = (self.own_tools(), Halt::default(), self.post.clone());
        self.tools = Tools { going: Some(Going { part: 0.0, say: "Starting".into(), halt: halt.clone() }), trouble: None };
        std::thread::spawn(move || {
            os::stay_awake(true);
            let r = install(&home, need, &halt, |part, say| post.tell(move |a, _| if let Some(g) = &mut a.tools.going { (g.part, g.say) = (part, say); }));
            os::stay_awake(false);
            post.tell(move |a, _| { a.tools.going = None; if let Err(t) = r && t != "Stopped" { a.tools.trouble = Some(t); } a.film(vec![]); });
        });
    }
    /// Only what the set-up put there.
    fn remove_tools(&mut self) {
        let home = self.own_tools();
        self.tools.going = Some(Going { part: 1.0, say: "Removing".into(), halt: Halt::default() });
        self.post.after(move || clear(&home), |a, _, _| a.tools.going = None);
    }
    /// Whether the tools are on this PC, and a button that puts them there.
    pub fn tools_row(&mut self, ui: &mut Ui, c: &mut Card, need: Level) {
        if let Some(g) = &self.tools.going {
            let (say, part, halt) = (g.say.clone(), g.part, g.halt.clone());
            return c.free(ui, |ui| {
                ui.horizontal(|ui| { soft(ui, say); ui.with_layout(Layout::right_to_left(Align::Center), |ui| if button(ui, "Stop", Kind::Plain, true) { halt.stop(); }); });
                bar(ui, part);
            });
        }
        let ready = self.tools_ready(need);
        let why = match need { Level::Photos => "Python picks the sharpest photos.", Level::Cameras => "Uses COLMAP and Python on this PC.", _ => "Uses COLMAP, PyTorch, gsplat and Brush, all free programs." };
        let size = match need { Level::Photos => "Downloads about 100 MB", Level::Cameras => "Downloads about 200 MB", _ => "Needs 15 GB with an NVIDIA card and downloads about 4 GB, or 3 GB without one. It goes" };
        let more = if ready { why.to_string() } else { format!("{why} {size} into {}.", self.own_tools().display()) };
        if c.row(ui, if ready { "Ready on this PC" } else { "Not set up on this PC yet" }, &more, |ui| if ready { let s = of(ui); let (r, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover()); icon(ui.painter(), Icon::Check, r.center(), 20.0, s.green); false } else { button(ui, "Install", Kind::Main, true) }) { self.install_tools(need); }
        if !ready && level(&self.own_tools()) == Level::None && need == Level::All && c.free(ui, |ui| link(ui, "Use another disk…")) {
            self.ask(|d| d.set_title("Choose where to keep the tools").pick_folder(), |a, _, p| { let p = if name(&p) == "Splat Viewer tools" { p } else { p.join("Splat Viewer tools") }; a.keep.set("tools folder", text(&p)); });
        }
        if let Some(t) = self.tools.trouble.clone() { c.free(ui, |ui| red(ui, t)); }
    }
    pub fn tools_card(&mut self, ui: &mut Ui) {
        card(ui, "Making Splats", |ui, c| {
            self.tools_row(ui, c, Level::All);
            let own = level(&self.own_tools()) != Level::None;
            if own && !self.tools_busy() && c.row(ui, "Remove the tools", &format!("They are in {}.", self.own_tools().display()), |ui| button(ui, "Remove", Kind::Plain, !self.maker.busy())) { self.remove_tools(); }
            if c.row(ui, "Splat Helper", "An app for another computer, Windows or Mac, that makes the splats there.", |ui| link(ui, "Get It")) { os::open(crate::GUIDE); }
        });
    }
}
/// Takes away what setup.ps1 puts in a folder, and the folder if there's nothing else in it.
pub fn clear(home: &Path) {
    for d in ["env", "tools", "python", "cache", "maker", "work"] { let _ = std::fs::remove_dir_all(home.join(d)); }
    for f in ["ready", "setup.ps1"] { let _ = std::fs::remove_file(home.join(f)); }
    let _ = std::fs::remove_dir(home);
}
pub fn own_home(k: &Keep) -> PathBuf { k.text("tools folder").map(PathBuf::from).unwrap_or_else(|| local_folder().join("Maker")) }
