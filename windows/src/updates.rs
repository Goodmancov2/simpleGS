//! New versions of the app, from the releases on GitHub. A release holds Splat-Viewer-Setup.exe, which is the app itself.
use crate::{App, Sheet, VERSION, base::*, install, look::*, net};
use egui::*;
use serde_json::Value;

const REPO: &str = "Goodmancov2/simpleGS";
const FILE: &str = "Splat-Viewer-Setup.exe";
#[derive(Clone, PartialEq, Debug)]
pub struct Version { number: String, notes: String, link: String, size: u64, sum: String }
#[derive(Clone, PartialEq, Default)]
pub enum Updates { #[default] Idle, Looking, Current, Found(Version), Fetching(Version, u64), Failed(String) }

fn newest() -> Try<Option<Version>> {
    let a = net::ask(&format!("https://api.github.com/repos/{REPO}/releases/latest"), None).map_err(|_| "GitHub can’t be reached. Check your internet connection.")?;
    if a.code == 404 { return Err("No version has been published on GitHub yet.".into()); }
    let v: Value = Some(&a.body).filter(|_| a.code == 200).and_then(|b| serde_json::from_slice(b).ok()).ok_or("GitHub couldn’t answer just now. Try again later.")?;
    understand(&v, VERSION)
}
fn understand(v: &Value, here: &str) -> Try<Option<Version>> {
    let t = |v: &Value| v.as_str().unwrap_or("").to_string();
    let number = t(&v["tag_name"]).trim_start_matches('v').to_string();
    if !newer(&number, here) { return Ok(None); }
    let f = v["assets"].as_array().into_iter().flatten().find(|f| f["name"] == FILE);
    let sum = f.and_then(|f| f["digest"].as_str()?.strip_prefix("sha256:").map(str::to_lowercase));
    match (f, sum) {
        (Some(f), Some(sum)) => Ok(Some(Version { notes: t(&v["body"]), link: t(&f["browser_download_url"]), size: f["size"].as_u64().unwrap_or(0), sum, number })),
        _ => Err(format!("Version {number} is out, but its download isn’t complete. Try again later.")),
    }
}

impl App {
    /// Once a day by itself, and then only heard when there is something new.
    pub fn look_quietly(&mut self) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        if !self.keep.on("look for updates", true) || now.saturating_sub(self.keep.get("looked for updates").as_u64().unwrap_or(0)) < 86_400 { return; }
        self.post.after(newest, move |a, _, r| { a.keep.set("looked for updates", now); if let Ok(Some(v)) = r { a.updates = Updates::Found(v); if a.sheet.is_none() { a.sheet = Some(Sheet::Update); } } });
    }
    pub fn look_for_update(&mut self) {
        if matches!(self.updates, Updates::Fetching(..)) { return; }
        self.updates = Updates::Looking;
        self.post.after(newest, |a, _, r| a.updates = match r { Ok(Some(v)) => Updates::Found(v), Ok(None) => Updates::Current, Err(t) => Updates::Failed(t) });
    }
    /// Fetches the new app, makes sure it is what GitHub says, puts it in this one's place and starts it.
    fn update(&mut self, v: Version) {
        if self.maker.busy() || self.tools_busy() { self.updates = Updates::Failed("A splat is being made. Update when it’s finished.".into()); return; }
        self.updates = Updates::Fetching(v.clone(), 0);
        let post = self.post.clone();
        self.post.after(move || -> Try<()> {
            let me = std::env::current_exe().map_err(|e| e.to_string())?;
            let new = above(&me).join("Splat Viewer.new");
            std::fs::write(&new, b"").map_err(|_| "The app can’t replace itself here. Move it to a folder of your own first.")?;
            let w = v.clone();
            net::fetch(&v.link, &new, &Halt::default(), |n| { let w = w.clone(); post.tell(move |a, _| a.updates = Updates::Fetching(w, n)); }).map_err(|_| "The download was interrupted. Nothing was changed.")?;
            if sha256(&new).ok() != Some(v.sum) { let _ = std::fs::remove_file(&new); return Err("The download was damaged. Nothing was changed.".into()); }
            install::swap(&new, &me).map_err(|_| "The new version couldn’t be put in place. Nothing was changed.")?;
            install::start(&me).map_err(|_| "The new version is installed. Close and open the app to use it.".into())
        }, |a, _, r| match r { Ok(()) => a.quit = true, Err(t) => a.updates = Updates::Failed(t) });
    }
    pub fn update_sheet(&mut self, ui: &mut Ui) -> bool {
        let mut go = false;
        match self.updates.clone() {
            Updates::Found(v) | Updates::Fetching(v, _) => {
                title(ui, format!("Version {} is available", v.number));
                soft(ui, format!("You have version {VERSION}. The download is {}.", size(v.size)));
                if !v.notes.is_empty() { ScrollArea::vertical().max_height(180.0).show(ui, |ui| ui.add(Label::new(&v.notes).wrap().selectable(true))); }
                if let Updates::Fetching(_, n) = self.updates { bar(ui, n as f32 / v.size.max(1) as f32); }
                else { ends(ui, |ui| { if button(ui, "Update and Reopen", Kind::Main, true) { self.update(v); } if button(ui, "Later", Kind::Plain, true) { go = true; } }); }
            }
            Updates::Failed(t) => { title(ui, "The app wasn’t updated"); soft(ui, t); ends(ui, |ui| go = button(ui, "Done", Kind::Main, true)); }
            _ => go = true,
        }
        go
    }
    pub fn update_card(&mut self, ui: &mut Ui) {
        card(ui, "Updates", |ui, c| {
            let mut v = self.keep.on("look for updates", true);
            if c.row(ui, "Check for updates once a day", "", |ui| switch(ui, &mut v)) { self.keep.set("look for updates", v); }
            let says = match &self.updates { Updates::Idle => "Not checked since the app was opened".into(), Updates::Looking => "Checking…".into(), Updates::Current => "Up to date".into(), Updates::Found(v) => format!("Version {} is available", v.number), Updates::Fetching(v, _) => format!("Updating to version {}…", v.number), Updates::Failed(t) => t.clone() };
            let now = self.updates.clone();
            c.row(ui, &format!("Version {VERSION}"), &says, |ui| match now {
                Updates::Looking | Updates::Fetching(..) => { ui.spinner(); }
                Updates::Found(v) => if button(ui, "Update and Reopen", Kind::Main, true) { self.update(v); },
                _ => if button(ui, "Check Now", Kind::Plain, true) { self.look_for_update(); },
            });
            if c.row(ui, "Updates come from", "", |ui| link(ui, REPO)) { crate::os::open(&format!("https://github.com/{REPO}")); }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_a_release() {
        let v = serde_json::json!({"tag_name": "v3.1", "body": "New", "assets": [{"name": "splat-viewer.zip"}, {"name": FILE, "size": 5, "digest": "sha256:AB", "browser_download_url": "https://x"}]});
        assert_eq!(understand(&v, "3.0").unwrap().unwrap(), Version { number: "3.1".into(), notes: "New".into(), link: "https://x".into(), size: 5, sum: "ab".into() });
        assert!(understand(&v, "3.1").unwrap().is_none());
        assert!(understand(&serde_json::json!({"tag_name": "v3.1", "assets": []}), "3.0").is_err());
    }
}
