//! Small things that every part of the app uses.
use crate::App;
use serde_json::{Value, json};
use std::{cmp::Ordering, path::{Path, PathBuf}, process::Command, sync::{Arc, atomic::AtomicBool, mpsc}};

pub type Try<T> = Result<T, String>;
type Later = Box<dyn FnOnce(&mut App, &egui::Context) + Send>;

/// Hands work back to the app's own thread, and wakes the window for it.
#[derive(Clone)]
pub struct Post { to: mpsc::Sender<Later>, pub wake: Arc<dyn Fn() + Send + Sync> }
impl Post {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> (Post, mpsc::Receiver<Later>) { let (to, all) = mpsc::channel(); (Post { to, wake: Arc::new(wake) }, all) }
    pub fn tell(&self, f: impl FnOnce(&mut App, &egui::Context) + Send + 'static) { let _ = self.to.send(Box::new(f)); (self.wake)(); }
    /// Does `work` on a thread of its own, then `then` in the app.
    pub fn after<T: Send + 'static>(&self, work: impl FnOnce() -> T + Send + 'static, then: impl FnOnce(&mut App, &egui::Context, T) + Send + 'static) {
        let p = self.clone();
        std::thread::spawn(move || { let r = work(); p.tell(move |a, c| then(a, c, r)); });
    }
}

/// Something that can be told to stop.
#[derive(Clone, Default)]
pub struct Halt(Arc<AtomicBool>);
impl Halt {
    pub fn stop(&self) { self.0.store(true, std::sync::atomic::Ordering::SeqCst) }
    pub fn stopped(&self) -> bool { self.0.load(std::sync::atomic::Ordering::SeqCst) }
}

// ---- where things are kept

fn folder(var: &str, mac: &str) -> PathBuf {
    if let Some(p) = std::env::var_os("SPLAT_VIEWER_HOME") { return PathBuf::from(p).join(var); } // for trying it out
    if cfg!(windows) { PathBuf::from(std::env::var_os(var).unwrap_or_default()).join("Splat Viewer") } else { PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(mac).join("Splat Viewer (Windows)") }
}
/// Settings: they move with the person.
pub fn settings_folder() -> PathBuf { folder("APPDATA", "Library/Application Support") }
/// Everything that can be made again: it stays on this PC.
pub fn local_folder() -> PathBuf { folder("LOCALAPPDATA", "Library/Caches") }

/// The settings, in one file. Written at once when something changes.
pub struct Keep { all: Value, file: PathBuf }
impl Keep {
    pub fn load() -> Keep { let file = settings_folder().join("settings.json"); Keep { all: std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).filter(Value::is_object).unwrap_or(json!({})), file } }
    pub fn get(&self, k: &str) -> &Value { &self.all[k] }
    pub fn on(&self, k: &str, other: bool) -> bool { self.all[k].as_bool().unwrap_or(other) }
    pub fn text(&self, k: &str) -> Option<&str> { self.all[k].as_str() }
    pub fn paths(&self, k: &str) -> Option<Vec<PathBuf>> { Some(self.all[k].as_array()?.iter().filter_map(|v| v.as_str().map(PathBuf::from)).collect()) }
    pub fn set(&mut self, k: &str, v: impl Into<Value>) {
        let v = v.into();
        if self.all[k] == v { return; }
        self.all[k] = v;
        let _ = write(&self.file, &serde_json::to_vec_pretty(&self.all).unwrap_or_default());
    }
}
/// Beside it first, then in its place, so that there is never half a file.
pub fn write(to: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(d) = to.parent() { std::fs::create_dir_all(d)?; }
    let part = to.with_extension("part");
    std::fs::write(&part, bytes)?;
    std::fs::rename(&part, to)
}
pub fn texts(v: &[PathBuf]) -> Value { v.iter().map(|p| text(p)).collect::<Vec<_>>().into() }

// ---- names

pub fn text(p: &Path) -> String { p.to_string_lossy().into_owned() }
/// The last part of a path, or the disk if that is all there is.
pub fn name(p: &Path) -> String { p.file_name().map_or_else(|| text(p), |n| n.to_string_lossy().into_owned()) }
pub fn stem(p: &Path) -> String { p.file_stem().map_or_else(|| text(p), |n| n.to_string_lossy().into_owned()) }
pub fn kind(p: &Path) -> String { p.extension().map_or(String::new(), |e| e.to_string_lossy().to_lowercase()) }
pub fn above(p: &Path) -> PathBuf { p.parent().map(Path::to_path_buf).unwrap_or_default() }
/// A name that isn't taken.
pub fn free(folder: &Path, name: &str, kind: &str) -> PathBuf {
    let mut p = folder.join(format!("{name}.{kind}"));
    let mut n = 1;
    while p.exists() { n += 1; p = folder.join(format!("{name} {n}.{kind}")); }
    p
}
/// What Windows takes as a file's name.
pub fn clean(s: &str) -> String {
    let t: String = s.trim().chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { '-' } else { c }).collect();
    let t = t.trim_end_matches(['.', ' ']).trim_start_matches('.').to_string();
    let bare = t.split('.').next().unwrap_or("").trim().to_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&bare.as_str()) || (bare.len() == 4 && (bare.starts_with("COM") || bare.starts_with("LPT")) && bare.ends_with(|c: char| c.is_ascii_digit()));
    if device { format!("{t}-") } else { t }
}
/// As people sort: "Mini 2" before "Mini 10".
pub fn order(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let num = |i: &mut std::iter::Peekable<std::str::Chars>| { let mut s = String::new(); while let Some(c) = i.next_if(|c| c.is_ascii_digit()) { s.push(c); } let t = s.trim_start_matches('0').to_string(); (t.len(), t) };
                match num(&mut x).cmp(&num(&mut y)) { Ordering::Equal => {} o => return o }
            }
            (Some(p), Some(q)) => { if p != q { return p.cmp(&q); } x.next(); y.next(); }
        }
    }
}

// ---- numbers as words

pub fn count(n: u64) -> String { let s = n.to_string(); let mut o = String::new(); for (i, c) in s.chars().enumerate() { if i > 0 && (s.len() - i) % 3 == 0 { o.push(','); } o.push(c); } o }
pub fn splats(n: u64) -> String { if n < 1_000_000 { format!("{} splats", count(n)) } else { format!("{:.1} million splats", n as f64 / 1e6) } }
pub fn some(n: usize, one: &str) -> String { if n == 1 { format!("1 {one}") } else { format!("{} {one}s", count(n as u64)) } }
pub fn size(n: u64) -> String {
    let (mut v, mut u) = (n as f64, 0);
    while v >= 1000.0 && u < 4 { v /= 1024.0; u += 1; }
    let t = ["bytes", "KB", "MB", "GB", "TB"][u];
    if u == 0 || v >= 100.0 { format!("{v:.0} {t}") } else { format!("{v:.1} {t}") }
}
pub fn left(seconds: u64) -> String {
    let m = (seconds as f64 / 60.0).round().max(1.0) as u64;
    if m < 60 { format!("About {} left", some(m as usize, "minute")) } else { let h = (m as f64 / 30.0).round() / 2.0; if h == 1.0 { "About 1 hour left".into() } else { format!("About {h} hours left") } }
}
pub fn clock(seconds: f64) -> String { let s = seconds.round() as u64; if s < 3600 { format!("{}:{:02}", s / 60, s % 60) } else { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } }
pub fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }
pub fn newer(a: &str, b: &str) -> bool { let v = |s: &str| s.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>(); let (mut a, mut b) = (v(a), v(b)); let n = a.len().max(b.len()); a.resize(n, 0); b.resize(n, 0); a > b }

pub fn sha256(p: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let (mut f, mut h, mut b) = (std::fs::File::open(p)?, Sha256::new(), vec![0; 1 << 20]);
    loop { let n = f.read(&mut b)?; if n == 0 { return Ok(hex(&h.finalize())); } h.update(&b[..n]); }
}

/// A program that runs without a window of its own.
pub fn quiet(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); }
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_and_numbers() {
        let mut v = vec!["Mini 10", "mini 2", "Mini", "car", "Mini 02b"];
        v.sort_by(|a, b| order(a, b));
        assert_eq!(v, ["car", "Mini", "mini 2", "Mini 02b", "Mini 10"]);
        assert_eq!((count(1234567), count(12), splats(1_500_000)), ("1,234,567".into(), "12".into(), "1.5 million splats".into()));
        assert_eq!((size(500), size(1_048_576), size(150 << 20)), ("500 bytes".into(), "1.0 MB".into(), "150 MB".into()));
        assert_eq!((clean(" a/b: c. "), clean("con"), clean("..x")), ("a-b- c".into(), "con-".into(), "x".into()));
        assert!(newer("3.0.1", "3.0") && newer("3.10", "3.9") && !newer("3.0", "3.0.0"));
        assert_eq!((left(20), left(3600), left(5400)), ("About 1 minute left".into(), "About 1 hour left".into(), "About 1.5 hours left".into()));
    }
}
