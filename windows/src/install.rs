//! Putting the app on this PC and taking it away again. The download is the app itself: opened from anywhere else, it offers
//! to put itself in place. Nothing needs an administrator.
use crate::{App, VERSION, base::*, look::*, os, tools};
use egui::*;
use std::path::{Path, PathBuf};

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\SplatViewer";
const KIND: &str = "SplatViewer.splat";
const EXE: &str = "Splat Viewer.exe";

#[derive(Clone, PartialEq)]
pub enum Setup { /// the app itself
    No, Ask(PathBuf), Remove { tools: bool }, Gone, Trouble(String) }

fn place() -> Option<PathBuf> { os::read(KEY, "InstallLocation").map(PathBuf::from) }
fn same(a: &Path, b: &Path) -> bool { match (a.canonicalize(), b.canonicalize()) { (Ok(a), Ok(b)) => a == b, _ => false } }
fn shortcut() -> PathBuf { os::programs().join("Splat Viewer.lnk") }

/// What to show first.
pub fn first(remove: bool) -> Setup {
    if remove { return Setup::Remove { tools: true }; }
    let me = std::env::current_exe().unwrap_or_default();
    // tried out without installing it: only the downloaded file asks
    if !cfg!(windows) || !stem(&me).to_lowercase().contains("setup") { return Setup::No; }
    Setup::Ask(place().unwrap_or_else(|| PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Programs\\Splat Viewer")))
}
/// Puts `new` where `at` is, even while that one is running.
pub fn swap(new: &Path, at: &Path) -> std::io::Result<()> {
    let old = above(at).join("Splat Viewer.old");
    let _ = std::fs::remove_file(&old);
    if at.exists() { std::fs::rename(at, &old)?; }
    if let Err(e) = std::fs::rename(new, at) { let _ = std::fs::rename(&old, at); return Err(e); }
    let _ = std::fs::remove_file(&old); // not yet, if it is running
    Ok(())
}
pub fn start(exe: &Path) -> std::io::Result<()> { std::process::Command::new(exe).arg("--after").arg(std::process::id().to_string()).current_dir(above(exe)).spawn().map(|_| ()) }
/// What the version before this one left behind.
pub fn tidy() { std::thread::spawn(|| { let f = above(&std::env::current_exe().unwrap_or_default()).join("Splat Viewer.old"); for _ in 0..20 { if !f.exists() || std::fs::remove_file(&f).is_ok() { break; } std::thread::sleep(std::time::Duration::from_millis(500)); } if place().is_some_and(|p| same(&p, &above(&std::env::current_exe().unwrap_or_default()))) { os::write(KEY, "DisplayVersion", VERSION); } }); }

fn put(folder: &Path) -> Try<()> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = folder.join(EXE);
    let new = folder.join("Splat Viewer.new");
    std::fs::create_dir_all(folder).and_then(|_| std::fs::copy(&me, &new)).map_err(|e| format!("Splat Viewer can’t be put in this folder. {e}"))?;
    swap(&new, &exe).map_err(|e| format!("Splat Viewer can’t be put in this folder. {e}"))?;
    let (e, f) = (text(&exe), text(folder));
    for (k, v) in [("DisplayName", "Splat Viewer"), ("DisplayVersion", VERSION), ("DisplayIcon", &e), ("Publisher", "simpleGS"), ("InstallLocation", &f), ("UninstallString", &format!("\"{e}\" --uninstall")), ("URLInfoAbout", "https://github.com/Goodmancov2/simpleGS")] { if !os::write(KEY, k, v) { return Err("Windows didn’t take the app’s details. Try again.".into()); } }
    for (k, v) in [("NoModify", 1), ("NoRepair", 1), ("EstimatedSize", std::fs::metadata(&exe).map_or(0, |m| m.len() as u32 / 1024))] { os::write_number(KEY, k, v); }
    os::shortcut(&shortcut(), &exe)?;
    // splat files open with it; .ply is only offered, as other apps use it too
    let c = r"Software\Classes\";
    os::write(&format!("{c}{KIND}"), "", "Splat");
    os::write(&format!(r"{c}{KIND}\DefaultIcon"), "", &format!("{e},0"));
    os::write(&format!(r"{c}{KIND}\shell\open\command"), "", &format!("\"{e}\" \"%1\""));
    for k in ["splatscene", "spz", "splat", "ply"] { os::write(&format!(r"{c}.{k}\OpenWithProgids"), KIND, ""); }
    for k in ["splatscene", "spz", "splat"] { if os::read(&format!("{c}.{k}"), "").is_none_or(|v| v.is_empty()) { os::write(&format!("{c}.{k}"), "", KIND); } }
    os::kinds_changed();
    Ok(())
}
fn take_away(with_tools: bool, tools_at: &Path) -> Try<()> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let folder = place().filter(|p| same(p, &above(&me))).ok_or("This copy isn’t the installed one. Remove it by deleting its file.")?;
    let c = r"Software\Classes\";
    for k in ["splatscene", "spz", "splat", "ply"] { os::forget_value(&format!(r"{c}.{k}\OpenWithProgids"), KIND); if os::read(&format!("{c}.{k}"), "").as_deref() == Some(KIND) { os::forget_value(&format!("{c}.{k}"), ""); } }
    os::forget(&format!("{c}{KIND}"));
    os::forget(KEY);
    os::kinds_changed();
    let _ = std::fs::remove_file(shortcut());
    if with_tools { tools::clear(tools_at); }
    let local = local_folder();
    for d in ["Covers", "Maker code"] { let _ = std::fs::remove_dir_all(local.join(d)); }
    let _ = std::fs::remove_dir(&local);
    for f in ["settings.json", "views.json", "other computer.json"] { let _ = std::fs::remove_file(settings_folder().join(f)); }
    let _ = std::fs::remove_dir(settings_folder());
    #[cfg(windows)]
    {
        // a running program can't delete itself, so Windows does it a moment later
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new(PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default()).join("System32\\cmd.exe")).raw_arg("/d /c \"for /l %i in (1,1,30) do if exist \"%SPLAT_EXE%\" (ping -n 2 127.0.0.1 >nul & del /f /q \"%SPLAT_EXE%\" \"%SPLAT_DIR%\\Splat Viewer.old\" 2>nul)& rmdir \"%SPLAT_DIR%\"\"")
            .env("SPLAT_EXE", &me).env("SPLAT_DIR", &folder).current_dir(std::env::temp_dir()).creation_flags(0x0800_0000).spawn();
    }
    #[cfg(not(windows))]
    let _ = folder;
    Ok(())
}

impl App {
    /// The small window that installs or removes the app.
    pub fn setup_page(&mut self, ui: &mut Ui) {
        let s = of(ui);
        let r = ui.max_rect();
        ui.painter().rect_filled(r, 0.0, s.page);
        let logo = Rect::from_center_size(pos2(r.center().x, r.top() + 70.0), vec2(84.0, 84.0));
        ui.painter().image(self.logo.id(), logo, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        ui.scope_builder(UiBuilder::new().max_rect(Rect::from_min_max(pos2(r.left() + 36.0, r.top() + 128.0), r.max - vec2(36.0, 24.0))), |ui| {
            ui.vertical_centered(|ui| ui.label(RichText::new("Splat Viewer").font(bold(20.0))));
            ui.add_space(6.0);
            let me = std::env::current_exe().unwrap_or_default();
            match self.setup.clone() {
                Setup::No => {}
                Setup::Ask(folder) => {
                    card(ui, "", |ui, c| if c.row(ui, "Install In", &text(&folder), |ui| button(ui, "Change…", Kind::Plain, true)) {
                        self.ask(|d| d.set_title("Choose where to install Splat Viewer").pick_folder(), |a, _, p| a.setup = Setup::Ask(if name(&p) == "Splat Viewer" { p } else { p.join("Splat Viewer") }));
                    });
                    soft(ui, format!("Version {VERSION}. Splat Viewer goes in the Start menu, and splat files open with it. To remove it, open Settings > Apps in Windows."));
                    let on = !self.asking;
                    ends(ui, |ui| {
                        if button_wide(ui, "Install", Kind::Main, on, 110.0, 32.0).clicked() { match put(&folder) { Ok(()) => match start(&folder.join(EXE)) { Ok(()) => self.quit = true, Err(e) => self.setup = Setup::Trouble(e.to_string()) }, Err(t) => self.setup = Setup::Trouble(t) } }
                        if button_wide(ui, "Open Without Installing", Kind::Plain, on, 0.0, 32.0).clicked() { self.setup = Setup::No; self.grow = true; }
                    });
                }
                Setup::Remove { mut tools } => {
                    let at = tools::own_home(&self.keep);
                    ui.add(Label::new("Remove Splat Viewer from this PC?").wrap());
                    soft(ui, "Your splats, videos and LUTs stay where they are. Its settings and covers go.");
                    if at.join("ready").exists() { card(ui, "", |ui, c| if c.row(ui, "Also remove the tools that make splats", &text(&at), |ui| switch(ui, &mut tools)) { self.setup = Setup::Remove { tools }; }); }
                    ends(ui, |ui| {
                        if button_wide(ui, "Remove", Kind::Red, true, 110.0, 32.0).clicked() { self.setup = match take_away(tools, &at) { Ok(()) => Setup::Gone, Err(t) => Setup::Trouble(t) }; }
                        if button_wide(ui, "Cancel", Kind::Plain, true, 0.0, 32.0).clicked() { self.quit = true; }
                    });
                }
                Setup::Gone => { ui.label("Splat Viewer has been removed."); ends(ui, |ui| if button_wide(ui, "Close", Kind::Main, true, 110.0, 32.0).clicked() { self.quit = true; }); }
                Setup::Trouble(t) => {
                    red(ui, t);
                    ends(ui, |ui| { if button_wide(ui, "Close", Kind::Plain, true, 0.0, 32.0).clicked() { self.quit = true; } if stem(&me).to_lowercase().contains("setup") && button_wide(ui, "Back", Kind::Main, true, 110.0, 32.0).clicked() { self.setup = first(false); } });
                }
            }
        });
    }
}
