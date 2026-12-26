//! Repositories in the sidebar, what is in them, and what has been fetched. Only public ones: the app does not sign in.
use crate::{App, Sheet, base::*, library::{self, KINDS, Place}, look::{self, *}, net, os};
use egui::*;
use serde_json::Value;
use std::{collections::HashMap, path::{Path, PathBuf}, time::{Duration, Instant}};

#[derive(Clone, PartialEq, Debug)]
pub struct Repo { pub owner: String, pub name: String }
impl Repo {
    pub fn id(&self) -> String { format!("{}/{}", self.owner, self.name).to_lowercase() }
    pub fn page(&self) -> String { format!("https://github.com/{}/{}", self.owner, self.name) }
    /// From a link, or from "owner/name".
    pub fn from(t: &str) -> Option<Repo> {
        let mut t = t.trim();
        for p in ["https://", "http://", "git@", "www."] { if t.get(..p.len()).is_some_and(|s| s.eq_ignore_ascii_case(p)) { t = &t[p.len()..]; } }
        if t.get(..10).is_some_and(|s| s.eq_ignore_ascii_case("github.com")) { t = t[10..].trim_start_matches(['/', ':']); }
        let mut w = t.split('/').filter(|w| !w.is_empty());
        let (o, n) = (w.next()?, w.next()?.split(['?', '#']).next()?);
        let n = n.strip_suffix(".git").unwrap_or(n);
        let fine = |s: &str| !s.is_empty() && s != "." && s != ".." && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
        (fine(o) && fine(n)).then(|| Repo { owner: o.into(), name: n.into() })
    }
}
/// A splat in a repository: one of its files, or something attached to a release.
#[derive(Clone)]
pub struct Remote { pub path: String, release: Option<String>, size: u64, version: String, link: String }
impl Remote {
    fn id(&self, r: &Repo) -> String { format!("{}|{}|{}", r.id(), self.release.as_deref().unwrap_or(""), self.path) }
    fn name(&self) -> String { stem(Path::new(&self.path)) }
}
#[derive(Default)]
pub struct Hub {
    pub repos: Vec<Repo>, /// by the repository's id: its splats, and when they were asked for
    pub lists: HashMap<String, (Vec<Remote>, Instant)>, looking: Option<String>, troubles: HashMap<String, String>,
    /// how many bytes of each download there are, and how to stop it
    going: HashMap<String, (u64, Halt)>,
}

fn ask(path: &str, r: &Repo) -> Try<Value> {
    let a = net::ask(&format!("https://api.github.com/repos/{}/{}/{path}", r.owner, r.name), None).map_err(|_| "GitHub can’t be reached. Check your internet connection.")?;
    match a.code {
        200 => serde_json::from_slice(&a.body).map_err(|_| "GitHub’s answer couldn’t be understood. Try again later.".into()),
        404 => Err(format!("There’s no public repository called “{}/{}”. Private ones can’t be added.", r.owner, r.name)),
        409 => Ok(serde_json::json!({"tree": []})), // nothing in it yet
        403 | 429 => {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            Err(format!("GitHub has had too many requests from this connection. Try again in {}.", a.again.filter(|t| *t > now).map_or("an hour".into(), |t| some(((t - now) / 60 + 1) as usize, "minute"))))
        }
        c => Err(format!("GitHub answered with an error ({c}). Try again later.")),
    }
}
fn ours(p: &str) -> bool { KINDS.contains(&kind(Path::new(p)).as_str()) && !p.split(['/', '\\']).any(|w| w == ".." || w.is_empty()) && !p.contains(':') }
fn encoded(p: &str) -> String { p.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }
fn read(r: &Repo) -> Try<Vec<Remote>> {
    let (files, releases) = std::thread::scope(|s| { let b = s.spawn(|| ask("releases?per_page=30", r)); (ask("git/trees/HEAD?recursive=1", r), b.join().unwrap()) });
    let (files, releases) = (files?, releases?);
    let t = |v: &Value| v.as_str().unwrap_or("").to_string();
    let mut out = vec![];
    for f in files["tree"].as_array().into_iter().flatten().filter(|f| f["type"] == "blob") {
        let p = t(&f["path"]);
        if ours(&p) { out.push(Remote { size: f["size"].as_u64().unwrap_or(0), version: t(&f["sha"]), link: format!("https://raw.githubusercontent.com/{}/{}/HEAD/{}", r.owner, r.name, encoded(&p)), path: p, release: None }); }
    }
    for l in releases.as_array().into_iter().flatten() { for f in l["assets"].as_array().into_iter().flatten() {
        let p = t(&f["name"]);
        if ours(&p) && !p.contains('/') { out.push(Remote { size: f["size"].as_u64().unwrap_or(0), version: format!("{} {}", f["id"], t(&f["updated_at"])), link: t(&f["browser_download_url"]), path: p, release: Some(t(&l["tag_name"])) }); }
    } }
    // a few at a time
    let mut kept = vec![];
    for lot in out.chunks(8) { kept.extend(std::thread::scope(|s| lot.iter().map(|f| s.spawn(|| checked(f, r))).collect::<Vec<_>>().into_iter().filter_map(|h| h.join().unwrap()).collect::<Vec<_>>())); }
    Ok(kept)
}
/// Big files are often kept elsewhere (Git LFS), with a note in their place. And many .ply files are ordinary 3D models.
fn checked(f: &Remote, r: &Repo) -> Option<Remote> {
    let mut f = f.clone();
    let (note, model) = (f.release.is_none() && f.size < 1024, f.path.to_lowercase().ends_with(".ply"));
    if !note && !model { return Some(f); }
    let start = |u: &str| net::ask(u, Some(4096)).ok().filter(|a| a.code < 300).map(|a| a.body);
    let Some(mut d) = start(&f.link) else { return Some(f) };
    if d.starts_with(b"version https://git-lfs") {
        f.size = String::from_utf8_lossy(&d).lines().find_map(|l| l.strip_prefix("size ")?.trim().parse().ok()).unwrap_or(0);
        f.link = format!("https://media.githubusercontent.com/media/{}/{}/HEAD/{}", r.owner, r.name, encoded(&f.path));
        if !model { return Some(f); }
        match start(&f.link) { Some(e) => d = e, None => return Some(f) }
    }
    (!model || d.windows(6).any(|w| w == b"f_dc_0")).then_some(f)
}

impl Hub { pub fn load(k: &Keep) -> Hub { Hub { repos: k.get("repositories").as_array().into_iter().flatten().filter_map(|v| Repo::from(v.as_str()?)).collect(), ..Default::default() } } }

impl App {
    fn keep_repos(&mut self) { let v: Vec<_> = self.hub.repos.iter().map(|r| format!("{}/{}", r.owner, r.name)).collect(); self.keep.set("repositories", v); }
    pub fn remove_repo(&mut self, r: &Repo) {
        self.hub.repos.retain(|x| x != r); self.hub.lists.remove(&r.id()); self.keep_repos();
        if self.library.place == Place::Repo(r.clone()) { let p = self.first_place(); self.go(p); }
    }
    pub fn add_repo_sheet(&mut self, ctx: &Context) {
        // most often the link has just been copied
        let t = crate::copied(ctx).filter(|t| t.len() < 300 && t.to_lowercase().contains("github.com/") && Repo::from(t).is_some()).map(|t| t.trim().to_string()).unwrap_or_default();
        self.sheet = Some(Sheet::Repo { text: t, problem: None, busy: false });
    }
    /// Looks at the repository first, so that a wrong link is found out at once.
    pub fn add_repo(&mut self, t: &str) {
        let Some(Sheet::Repo { problem, busy, .. }) = &mut self.sheet else { return };
        let Some(r) = Repo::from(t) else { *problem = Some("That isn’t a link to a GitHub repository.".into()); return };
        if let Some(old) = self.hub.repos.iter().find(|x| x.id() == r.id()).cloned() { self.sheet = None; self.go(Place::Repo(old)); return; }
        (*busy, *problem) = (true, None);
        let q = r.clone();
        self.post.after(move || read(&q), move |a, _, l| {
            // unless it was cancelled meanwhile
            let Some(Sheet::Repo { problem, busy, .. }) = &mut a.sheet else { return };
            match l { Ok(l) => { a.sheet = None; a.hub.lists.insert(r.id(), (l, Instant::now())); a.hub.repos.push(r.clone()); a.keep_repos(); a.go(Place::Repo(r)); } Err(t) => (*busy, *problem) = (false, Some(t)) }
        });
    }
    /// GitHub allows 60 questions an hour, so a list is good for ten minutes unless asked for.
    pub fn look_repo(&mut self, r: &Repo, now: bool) {
        let id = r.id();
        if self.hub.looking.is_some() || (!now && (self.hub.lists.get(&id).is_some_and(|l| l.1.elapsed() < Duration::from_secs(600)) || self.hub.troubles.contains_key(&id))) { return; }
        self.hub.looking = Some(id.clone()); self.hub.troubles.remove(&id);
        let r = r.clone();
        self.post.after(move || read(&r), move |a, _, l| {
            a.hub.looking = None;
            match l { Ok(l) => { a.hub.lists.insert(id, (l, Instant::now())); } Err(t) if a.hub.lists.contains_key(&id) => { a.hub.lists.get_mut(&id).unwrap().1 = Instant::now(); a.message("The list wasn’t refreshed", &t); } Err(t) => { a.hub.troubles.insert(id, t); } }
        });
    }
    pub fn hub_busy(&self) -> bool { self.hub.looking.is_some() }
    pub fn downloads(&self) -> Option<PathBuf> { Some(self.library.folders.first()?.join("GitHub")) }
    fn remote_home(&self, r: &Repo, f: &Remote) -> Option<PathBuf> {
        let mut p = self.downloads()?.join(&r.owner).join(&r.name);
        if let Some(l) = &f.release { p.push(clean(&l.replace("..", "-"))); }
        for w in f.path.split('/') { p.push(clean(w)); }
        Some(p)
    }
    fn fetch(&mut self, r: &Repo, f: &Remote, open: bool) {
        let id = f.id(r);
        if self.hub.going.contains_key(&id) { return; }
        self.hub.troubles.remove(&id);
        let mut bad = |t: &str| { self.hub.troubles.insert(id.clone(), t.into()); };
        let Some(d) = self.library.folders.first() else { return bad("Add a folder to the sidebar first, to keep downloads in") };
        if !d.is_dir() { return bad("Connect the disk your splats are on"); }
        if os::room(d).is_some_and(|n| n < f.size + 100_000_000) { return bad("There isn’t enough room on the disk"); }
        let to = self.remote_home(r, f).unwrap();
        let halt = Halt::default();
        self.hub.going.insert(id.clone(), (0, halt.clone()));
        let (post, f, r) = (self.post.clone(), f.clone(), r.clone());
        std::thread::spawn(move || {
            let part = above(&to).join(format!(".{}.part", name(&to)));
            let run = || -> Try<()> {
                std::fs::create_dir_all(above(&to)).map_err(|_| "The download couldn’t be saved")?;
                net::fetch(&f.link, &part, &halt, |n| { let i = id.clone(); post.tell(move |a, _| if let Some(g) = a.hub.going.get_mut(&i) { g.0 = n; }); })?;
                if f.size > 0 && std::fs::metadata(&part).map_or(0, |m| m.len()) != f.size { return Err("The download was damaged".into()); }
                std::fs::rename(&part, &to).map_err(|_| "The download couldn’t be saved".into())
            };
            let out = run();
            let _ = std::fs::remove_file(&part);
            post.tell(move |a, _| {
                if a.hub.going.remove(&id).is_none() { return; }
                if let Err(t) = out { a.hub.troubles.insert(id, t); return; }
                let mut m = a.keep.get("fetched").as_object().cloned().unwrap_or_default();
                m.insert(text(&to), f.version.clone().into());
                a.keep.set("fetched", m);
                a.covers.changed(&to);
                a.library.look();
                if open && a.library.place == Place::Repo(r) && a.library.path.is_empty() && !a.maker.showing { a.open(&to); }
            });
        });
    }
    pub fn repo_shelf(&mut self, ui: &mut Ui, r: &Repo) {
        self.look_repo(r, false);
        let id = r.id();
        let Some((all, _)) = self.hub.lists.get(&id) else {
            match self.hub.troubles.get(&id).cloned() {
                Some(t) => nothing(ui, Icon::Cloud, "The List Can’t Be Loaded", &t, |ui| if button(ui, "Try Again", Kind::Main, true) { self.look_repo(r, true); }),
                None => { let c = look::of(ui).soft; Spinner::new().color(c).paint_at(ui, Rect::from_center_size(ui.max_rect().center(), vec2(24.0, 24.0))); }
            }
            return;
        };
        let find = self.library.search.to_lowercase();
        let shown: Vec<_> = all.iter().filter(|f| find.is_empty() || f.path.to_lowercase().contains(&find)).cloned().collect();
        if all.is_empty() { return nothing(ui, Icon::Folder, "No Splats", "This repository has no .splatscene, .ply, .spz or .splat files, or none that hold splats.", |_| {}); }
        if shown.is_empty() { return nothing(ui, Icon::Search, &format!("No Results for “{}”", self.library.search), "Check the spelling, or try another search.", |_| {}); }
        self.grid(ui, shown.len(), |a, ui, n, q| {
            let f = &shown[n];
            let kept = if a.hub.going.contains_key(&f.id(r)) { None } else { a.remote_home(r, f).filter(|p| p.is_file()) };
            let Some(v) = kept.as_deref().and_then(library::splat) else { return a.remote_tile(ui, q, r, f) };
            let new = a.keep.get("fetched")[text(&v.path)].as_str().is_some_and(|k| k != f.version);
            a.splat_tile(ui, q, &v, new.then_some("Newer version on GitHub"));
            if new {
                let b = Rect::from_min_size(q.min + vec2(q.width() - 44.0, 8.0), vec2(36.0, 36.0));
                ui.scope_builder(UiBuilder::new().max_rect(b).id_salt(&f.path), |ui| if round(ui, Icon::CloudDown, "Download the newer version", true) { a.fetch(r, f, false); });
            }
        });
    }
    fn remote_tile(&mut self, ui: &mut Ui, r: Rect, repo: &Repo, f: &Remote) {
        let (s, id) = (look::of(ui), f.id(repo));
        let a = ui.interact(r, ui.scope_id().with(&id), Sense::click());
        let top = Rect::from_min_size(r.min, vec2(r.width(), r.width() / 1.6));
        ui.painter().rect_filled(top, 14.0, if a.hovered() { s.over } else { s.fill });
        let going = self.hub.going.get(&id).map(|g| g.0);
        let detail = match going {
            Some(n) => {
                let part = n as f32 / f.size.max(1) as f32;
                ui.painter().circle_stroke(top.center(), 17.0, Stroke::new(3.0, s.over));
                let v: Vec<_> = (0..=40).map(|i| { let t = (i as f32 / 40.0 * part.min(1.0) - 0.25) * std::f32::consts::TAU; top.center() + vec2(t.cos(), t.sin()) * 17.0 }).collect();
                ui.painter().add(Shape::line(v, Stroke::new(3.0, s.tint)));
                icon(ui.painter(), Icon::Stop, top.center(), 20.0, s.soft);
                format!("{:.0}% of {}", part * 100.0, size(f.size))
            }
            None => { icon(ui.painter(), Icon::CloudDown, top.center(), 40.0, s.soft); self.hub.troubles.get(&id).cloned().unwrap_or_else(|| match &f.release { Some(l) => format!("{}, release {l}", size(f.size)), None => size(f.size) }) }
        };
        library::caption(ui, r, &f.name(), &detail);
        a.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Download {}", f.name())));
        if a.clicked() { if going.is_some() { if let Some(g) = self.hub.going.remove(&id) { g.1.stop(); } } else { self.fetch(repo, f, true); } }
        a.on_hover_text(if going.is_some() { "Stop the download" } else { "Download and open" });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn links() {
        let r = Repo { owner: "Goodmancov2".into(), name: "simpleGS".into() };
        for t in ["https://github.com/Goodmancov2/simpleGS", " github.com/Goodmancov2/simpleGS.git ", "Goodmancov2/simpleGS", "git@github.com:Goodmancov2/simpleGS.git", "https://www.github.com/Goodmancov2/simpleGS/tree/main?x#y"] { assert_eq!(Repo::from(t), Some(r.clone()), "{t}"); }
        for t in ["", "simpleGS", "https://github.com/", "a/../b", "a b/c"] { assert_eq!(Repo::from(t), None, "{t}"); }
        assert!(ours("a/b.ply") && !ours("../b.ply") && !ours("a/b.txt") && !ours("C:/x.ply"));
        assert_eq!(encoded("a b/ü.ply"), "a%20b/%C3%BC.ply");
    }
}
