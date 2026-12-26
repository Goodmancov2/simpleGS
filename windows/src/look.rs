//! How things look: colours, letters, icons and the few controls the app is made of.
use egui::{epaint::PathStroke, *};

#[derive(Clone, Copy)]
pub struct Skin { pub text: Color32, pub soft: Color32, pub faint: Color32, pub page: Color32, pub side: Color32, pub card: Color32, pub fill: Color32, pub over: Color32, pub line: Color32, pub tint: Color32, pub red: Color32, pub green: Color32, pub glass: Color32, pub edge: Color32, pub sheet: Color32 }

const fn grey(v: u8) -> Color32 { Color32::from_gray(v) }
fn white(a: u8) -> Color32 { Color32::from_white_alpha(a) }
fn black(a: u8) -> Color32 { Color32::from_black_alpha(a) }

pub fn skin(dark: bool) -> Skin {
    if dark {
        Skin { text: grey(242), soft: white(145), faint: white(70), page: grey(28), side: grey(39), card: white(11), fill: white(14), over: white(26), line: white(20), tint: Color32::from_rgb(10, 132, 255), red: Color32::from_rgb(255, 105, 97), green: Color32::from_rgb(48, 209, 88), glass: Color32::from_rgba_unmultiplied(52, 52, 54, 214), edge: white(30), sheet: grey(44) }
    } else {
        Skin { text: grey(26), soft: black(140), faint: black(75), page: Color32::WHITE, side: grey(243), card: black(9), fill: black(12), over: black(24), line: black(20), tint: Color32::from_rgb(0, 122, 255), red: Color32::from_rgb(200, 30, 24), green: Color32::from_rgb(40, 160, 70), glass: Color32::from_rgba_unmultiplied(255, 255, 255, 232), edge: black(26), sheet: grey(250) }
    }
}
pub fn of(ui: &Ui) -> Skin { skin(ui.visuals().dark_mode) }

pub fn bold(size: f32) -> FontId { FontId::new(size, FontFamily::Name("bold".into())) }
pub fn plain(size: f32) -> FontId { FontId::proportional(size) }

/// The system's own letters, so the app fits in and nothing has to be shipped.
fn fonts() -> FontDefinitions {
    let first = |all: &[&str]| all.iter().find_map(|p| std::fs::read(p).ok());
    let root = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into());
    let w = |f: &str| format!("{root}\\Fonts\\{f}");
    let mut d = FontDefinitions::empty();
    let mut put = |name: &str, bytes: Option<Vec<u8>>| if let Some(b) = bytes { d.font_data.insert(name.into(), std::sync::Arc::new(FontData::from_owned(b))); true } else { false };
    let normal = put("normal", first(&[&w("segoeui.ttf"), &w("arial.ttf"), "/System/Library/Fonts/Supplemental/Arial.ttf"]));
    let thick = put("thick", first(&[&w("seguisb.ttf"), &w("arialbd.ttf"), "/System/Library/Fonts/Supplemental/Arial Bold.ttf"]));
    // for names in other scripts
    let more: Vec<String> = [("asia", "msyh.ttc"), ("japan", "YuGothM.ttc"), ("korea", "malgun.ttf"), ("signs", "seguisym.ttf")].iter().filter(|(n, f)| put(n, first(&[&w(f)]))).map(|(n, _)| n.to_string()).collect();
    let list = |a: &[(&str, bool)]| a.iter().filter(|x| x.1).map(|x| x.0.to_string()).chain(more.iter().cloned()).collect::<Vec<_>>();
    d.families.insert(FontFamily::Proportional, list(&[("normal", normal), ("thick", !normal && thick)]));
    d.families.insert(FontFamily::Name("bold".into()), list(&[("thick", thick), ("normal", normal)]));
    d.families.insert(FontFamily::Monospace, list(&[("normal", normal), ("thick", !normal && thick)]));
    d
}

pub fn dress(ctx: &Context) {
    ctx.set_fonts(fonts());
    for theme in [Theme::Dark, Theme::Light] {
        let s = skin(theme == Theme::Dark);
        ctx.style_mut_of(theme, |st| {
            use TextStyle::*;
            st.text_styles = [(Small, plain(11.5)), (Body, plain(13.5)), (Button, plain(13.5)), (Heading, bold(15.0)), (Monospace, plain(13.0))].into();
            st.interaction.selectable_labels = false;
            st.interaction.tooltip_delay = 0.6;
            st.spacing.item_spacing = vec2(8.0, 8.0);
            st.spacing.button_padding = vec2(12.0, 6.0);
            st.spacing.interact_size.y = 28.0;
            st.spacing.menu_margin = Margin::same(6);
            st.spacing.scroll = style::ScrollStyle::floating();
            let v = &mut st.visuals;
            v.override_text_color = Some(s.text);
            v.panel_fill = s.page;
            (v.window_fill, v.extreme_bg_color, v.faint_bg_color) = (s.sheet, if theme == Theme::Dark { grey(20) } else { Color32::WHITE }, s.fill);
            v.window_stroke = Stroke::new(1.0, s.edge);
            v.window_corner_radius = CornerRadius::same(16);
            v.menu_corner_radius = CornerRadius::same(11);
            v.popup_shadow = Shadow { offset: [0, 6], blur: 22, spread: 0, color: black(if theme == Theme::Dark { 110 } else { 45 }) };
            v.window_shadow = Shadow { offset: [0, 12], blur: 48, spread: 0, color: black(if theme == Theme::Dark { 130 } else { 60 }) };
            v.selection.bg_fill = s.tint.gamma_multiply(0.45);
            v.selection.stroke = Stroke::new(1.0, s.tint);
            v.hyperlink_color = s.tint;
            v.error_fg_color = s.red;
            for (w, fill) in [(&mut v.widgets.inactive, Color32::TRANSPARENT), (&mut v.widgets.hovered, s.over), (&mut v.widgets.active, s.over), (&mut v.widgets.open, s.over)] {
                (w.bg_fill, w.weak_bg_fill, w.bg_stroke, w.corner_radius, w.expansion) = (fill, fill, Stroke::NONE, CornerRadius::same(7), 0.0);
                w.fg_stroke = Stroke::new(1.0, s.text);
            }
            v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, s.line);
            v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, s.text);
        });
    }
}

// ---- icons, drawn on a grid of 24

#[derive(Clone, Copy, PartialEq)]
pub enum Icon { Reset, Camera, Sliders, Gear, Search, Folder, Clock, Plus, Refresh, Remove, Back, CloudDown, Cloud, Video, Check, Warning, Sidebar, Sort, Stop, Close, Chevron, Disk }

pub fn icon(p: &Painter, i: Icon, at: Pos2, size: f32, c: Color32) {
    let k = size / 24.0;
    let w = (1.7 * k).max(1.2);
    let at_ = |x: f32, y: f32| at + vec2(x - 12.0, y - 12.0) * k;
    let line = |v: &[(f32, f32)]| { p.add(Shape::line(v.iter().map(|&(x, y)| at_(x, y)).collect(), PathStroke::new(w, c))); };
    let ring = |v: Vec<Pos2>| { p.add(Shape::closed_line(v, PathStroke::new(w, c))); };
    let curve = |x: f32, y: f32, r: f32, a: f32, b: f32| -> Vec<Pos2> { (0..=24).map(|i| { let t = (a + (b - a) * i as f32 / 24.0).to_radians(); at_(x + r * t.cos(), y + r * t.sin()) }).collect() };
    let arc = |x, y, r, a, b| { p.add(Shape::line(curve(x, y, r, a, b), PathStroke::new(w, c))); };
    let circle = |x, y, r: f32| { p.circle_stroke(at_(x, y), r * k, Stroke::new(w, c)); };
    let boxed = |x: f32, y: f32, x2: f32, y2: f32, r: f32| { p.rect_stroke(Rect::from_min_max(at_(x, y), at_(x2, y2)), CornerRadius::same((r * k).round() as u8), Stroke::new(w, c), StrokeKind::Middle); };
    match i {
        Icon::Reset => { arc(12.0, 12.5, 7.5, -140.0, 170.0); line(&[(5.6, 3.6), (5.9, 8.0), (10.3, 7.8)]); }
        Icon::Refresh => { arc(12.0, 12.5, 7.5, -40.0, -350.0); line(&[(18.4, 3.6), (18.1, 8.0), (13.7, 7.8)]); }
        Icon::Camera => { let mut v = vec![]; for (x, y) in [(3.0, 8.5), (4.5, 7.0), (7.6, 7.0), (9.2, 4.6), (14.8, 4.6), (16.4, 7.0), (19.5, 7.0), (21.0, 8.5), (21.0, 18.0), (19.5, 19.5), (4.5, 19.5), (3.0, 18.0)] { v.push(at_(x, y)); } ring(v); circle(12.0, 13.0, 3.8); }
        Icon::Sliders => for (y, x) in [(6.0, 15.5), (12.0, 8.5), (18.0, 13.5)] { line(&[(3.5, y), (x - 2.3, y)]); line(&[(x + 2.3, y), (20.5, y)]); circle(x, y, 2.3); },
        Icon::Gear => {
            circle(12.0, 12.0, 3.1);
            ring((0..96).map(|i| { let t = i as f32 / 96.0 * std::f32::consts::TAU; let s = (t * 8.0).cos(); let r = 8.1 + 1.25 * (s * 2.6).clamp(-1.0, 1.0); at_(12.0 + r * t.cos(), 12.0 + r * t.sin()) }).collect());
        }
        Icon::Search => { circle(10.5, 10.5, 6.2); line(&[(15.1, 15.1), (20.0, 20.0)]); }
        Icon::Folder => ring([curve(5.0, 7.0, 2.0, 180.0, 270.0), curve(8.6, 7.0, 2.0, 270.0, 315.0), curve(11.4, 5.2, 2.0, 135.0, 90.0), curve(19.0, 9.2, 2.0, 270.0, 360.0), curve(19.0, 17.0, 2.0, 0.0, 90.0), curve(5.0, 17.0, 2.0, 90.0, 180.0)].concat()),
        Icon::Clock => { circle(12.0, 12.0, 8.4); line(&[(12.0, 7.0), (12.0, 12.3), (15.6, 14.2)]); }
        Icon::Plus => { line(&[(12.0, 5.0), (12.0, 19.0)]); line(&[(5.0, 12.0), (19.0, 12.0)]); }
        Icon::Remove => { circle(12.0, 12.0, 8.4); line(&[(8.2, 12.0), (15.8, 12.0)]); }
        Icon::Back => line(&[(14.5, 5.0), (8.0, 12.0), (14.5, 19.0)]),
        Icon::Chevron => line(&[(7.0, 10.0), (12.0, 15.0), (17.0, 10.0)]),
        Icon::Cloud | Icon::CloudDown => {
            let mut v = curve(7.2, 14.0, 4.2, 90.0, 235.0); v.extend(curve(11.4, 10.2, 5.2, 195.0, 335.0)); v.extend(curve(17.2, 14.2, 4.0, -75.0, 90.0));
            if i == Icon::Cloud { ring(v) } else {
                let cut = v.len() - 1;
                p.add(Shape::line(v[..=cut].to_vec(), PathStroke::new(w, c)));
                line(&[(12.0, 12.5), (12.0, 21.0)]); line(&[(9.0, 18.2), (12.0, 21.2), (15.0, 18.2)]);
            }
        }
        Icon::Video => { boxed(2.5, 6.5, 15.5, 17.5, 2.5); ring([(15.5, 10.8), (21.0, 7.6), (21.0, 16.4), (15.5, 13.2)].iter().map(|&(x, y)| at_(x, y)).collect()); line(&[(9.0, 9.4), (9.0, 14.6)]); line(&[(6.4, 12.0), (11.6, 12.0)]); }
        Icon::Check => { p.circle_filled(at, 9.5 * k, c); p.add(Shape::line([(7.8, 12.4), (10.8, 15.3), (16.3, 8.9)].iter().map(|&(x, y)| at_(x, y)).collect(), PathStroke::new(w * 1.1, Color32::WHITE))); }
        Icon::Warning => { ring([(12.0, 3.8), (21.3, 19.6), (2.7, 19.6)].iter().map(|&(x, y)| at_(x, y)).collect()); line(&[(12.0, 9.5), (12.0, 14.2)]); p.circle_filled(at_(12.0, 16.9), 1.1 * k, c); }
        Icon::Sidebar => { boxed(3.0, 5.0, 21.0, 19.0, 3.5); line(&[(9.3, 5.0), (9.3, 19.0)]); }
        Icon::Sort => { line(&[(8.0, 19.0), (8.0, 5.5)]); line(&[(4.8, 8.7), (8.0, 5.3), (11.2, 8.7)]); line(&[(16.0, 5.0), (16.0, 18.5)]); line(&[(12.8, 15.3), (16.0, 18.7), (19.2, 15.3)]); }
        Icon::Stop => { p.rect_filled(Rect::from_min_max(at_(8.0, 8.0), at_(16.0, 16.0)), 1.5 * k, c); }
        Icon::Close => { line(&[(6.5, 6.5), (17.5, 17.5)]); line(&[(17.5, 6.5), (6.5, 17.5)]); }
        Icon::Disk => { boxed(3.0, 8.0, 21.0, 17.0, 3.0); p.circle_filled(at_(17.0, 12.5), 1.2 * k, c); line(&[(6.0, 3.8), (18.0, 21.2)]); }
    }
}

// ---- controls

/// The see-through plate that things over a picture stand on.
pub fn plate(p: &Painter, r: Rect, round: f32, s: &Skin) {
    p.add(Shadow { offset: [0, 2], blur: 12, spread: 0, color: black(38) }.as_shape(r, round));
    p.rect(r, round, s.glass, Stroke::new(1.0, s.edge), StrokeKind::Inside);
}
fn hand(r: Response) -> Response { if r.enabled() { r.on_hover_cursor(CursorIcon::PointingHand) } else { r } }

/// Round buttons with an icon, side by side on one plate.
pub fn rounds<const N: usize>(ui: &mut Ui, all: [(Icon, &str, bool); N]) -> [Response; N] {
    let s = of(ui);
    let (r, _) = ui.allocate_exact_size(vec2(36.0 * N as f32, 36.0), Sense::hover());
    plate(ui.painter(), r, 18.0, &s);
    std::array::from_fn(|n| {
        let (i, tip, on) = all[n];
        let b = Rect::from_min_size(r.min + vec2(36.0 * n as f32, 0.0), vec2(36.0, 36.0));
        let a = ui.interact(b, ui.scope_id().with(("round", tip)), if on { Sense::click() } else { Sense::hover() });
        if on && (a.hovered() || a.has_focus()) { ui.painter().circle_filled(b.center(), 15.0, if a.is_pointer_button_down_on() { s.over.gamma_multiply(1.6) } else { s.over }); }
        icon(ui.painter(), i, b.center(), 19.0, if on { s.text } else { s.faint });
        a.widget_info(|| WidgetInfo::labeled(Role::Button, on, tip));
        a.on_hover_text(tip)
    })
}
pub fn round(ui: &mut Ui, i: Icon, tip: &str, on: bool) -> bool { rounds(ui, [(i, tip, on)])[0].clicked() }

/// An icon that can be clicked, with nothing around it.
pub fn small(ui: &mut Ui, i: Icon, tip: &str) -> bool {
    let (r, a) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    let s = of(ui);
    if a.hovered() || a.has_focus() { ui.painter().rect_filled(r, 7.0, s.over); }
    icon(ui.painter(), i, r.center(), 18.0, s.soft);
    a.widget_info(|| WidgetInfo::labeled(Role::Button, true, tip));
    a.on_hover_text(tip).clicked()
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind { Plain, Main, Red }
pub fn button_wide(ui: &mut Ui, text: &str, kind: Kind, on: bool, wide: f32, tall: f32) -> Response {
    let s = of(ui);
    let c = match kind { _ if !on => s.faint, Kind::Plain => s.text, Kind::Main => Color32::WHITE, Kind::Red => s.red };
    let g = ui.painter().layout_no_wrap(text.into(), if kind == Kind::Main { bold(13.5) } else { plain(13.5) }, c);
    let (r, a) = ui.allocate_exact_size(vec2((g.size().x + 26.0).max(wide), tall), if on { Sense::click() } else { Sense::hover() });
    let fill = match kind { Kind::Main if on => s.tint, _ => s.fill };
    ui.painter().rect_filled(r, tall / 2.0, fill);
    if on && a.hovered() { ui.painter().rect_filled(r, tall / 2.0, if kind == Kind::Main { white(if a.is_pointer_button_down_on() { 50 } else { 24 }) } else { s.fill }); }
    if a.has_focus() { ui.painter().rect_stroke(r.expand(2.0), tall / 2.0 + 2.0, Stroke::new(2.0, s.tint.gamma_multiply(0.7)), StrokeKind::Middle); }
    ui.painter().galley(r.center() - g.size() / 2.0, g, c);
    a.widget_info(|| WidgetInfo::labeled(Role::Button, on, text));
    a
}
pub fn button(ui: &mut Ui, text: &str, kind: Kind, on: bool) -> bool { button_wide(ui, text, kind, on, 0.0, 28.0).clicked() }

pub fn link(ui: &mut Ui, text: &str) -> bool {
    let s = of(ui);
    let g = ui.painter().layout_no_wrap(text.into(), plain(13.5), s.tint);
    let (r, a) = ui.allocate_exact_size(g.size(), Sense::click());
    if a.hovered() || a.has_focus() { ui.painter().hline(r.x_range(), r.bottom() - 1.0, Stroke::new(1.0, s.tint)); }
    ui.painter().galley(r.min, g, s.tint);
    a.widget_info(|| WidgetInfo::labeled(Role::Link, true, text));
    hand(a).clicked()
}

/// A few choices side by side. Returns the one that was clicked.
pub fn segments(ui: &mut Ui, all: &[&str], now: usize, each: f32, glass: bool) -> Option<usize> {
    let (s, h) = (of(ui), if glass { 36.0 } else { 28.0 });
    let (r, _) = ui.allocate_exact_size(vec2(each * all.len() as f32, h), Sense::hover());
    if glass { plate(ui.painter(), r, h / 2.0, &s) } else { ui.painter().rect_filled(r, h / 2.0, s.fill); }
    let id = ui.scope_id().with(all);
    // the light part glides to its new place
    let x = ui.ctx().animate_value_with_time(id, now as f32, 0.14);
    let lit = Rect::from_min_size(r.min + vec2(each * x, 0.0), vec2(each, h)).shrink(3.0);
    ui.painter().rect_filled(lit, lit.height() / 2.0, if ui.visuals().dark_mode { white(44) } else if glass { black(22) } else { Color32::WHITE });
    let mut out = None;
    for (n, t) in all.iter().enumerate() {
        let b = Rect::from_min_size(r.min + vec2(each * n as f32, 0.0), vec2(each, h));
        let a = ui.interact(b, id.with(n), Sense::click());
        a.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, n == now, *t));
        if a.has_focus() { ui.painter().rect_stroke(b.shrink(3.0), h / 2.0, Stroke::new(2.0, s.tint.gamma_multiply(0.7)), StrokeKind::Middle); }
        ui.painter().text(b.center(), Align2::CENTER_CENTER, t, if n == now { bold(13.5) } else { plain(13.5) }, if n == now || a.hovered() { s.text } else { s.soft });
        if a.clicked() && n != now { out = Some(n); }
    }
    out
}

pub fn switch(ui: &mut Ui, on: &mut bool) -> bool {
    let (r, a) = ui.allocate_exact_size(vec2(40.0, 24.0), Sense::click());
    if a.clicked() { *on = !*on; }
    let (s, t) = (of(ui), ui.ctx().animate_bool_with_time(a.id, *on, 0.12));
    ui.painter().rect_filled(r, 12.0, s.over.lerp_to_gamma(s.tint, t));
    ui.painter().circle_filled(pos2(egui::lerp(r.left() + 12.0..=r.right() - 12.0, t), r.center().y), 9.5, Color32::WHITE);
    if a.has_focus() { ui.painter().rect_stroke(r.expand(2.0), 14.0, Stroke::new(2.0, s.tint.gamma_multiply(0.7)), StrokeKind::Middle); }
    a.widget_info(|| WidgetInfo::selected(Role::Switch, true, *on, ""));
    a.clicked()
}

/// `at` goes from 0 to 1. True if it was moved.
pub fn slide(ui: &mut Ui, at: &mut f32, on: bool) -> bool {
    let (r, a) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), if on { Sense::click_and_drag() } else { Sense::hover() });
    let (s, from, to) = (of(ui), r.left() + 10.0, r.right() - 10.0);
    let was = *at;
    if on && (a.dragged() || a.clicked() || a.is_pointer_button_down_on()) && let Some(p) = a.interact_pointer_pos() { *at = ((p.x - from) / (to - from)).clamp(0.0, 1.0); }
    if a.has_focus() { let d = ui.input(|i| i.key_pressed(Key::ArrowRight) as i32 - i.key_pressed(Key::ArrowLeft) as i32); *at = (*at + d as f32 * 0.02).clamp(0.0, 1.0); }
    let x = egui::lerp(from..=to, at.clamp(0.0, 1.0));
    let bar = |a: f32, b: f32| Rect::from_min_max(pos2(a, r.center().y - 2.0), pos2(b, r.center().y + 2.0));
    ui.painter().rect_filled(bar(r.left(), r.right()), 2.0, s.over);
    ui.painter().rect_filled(bar(r.left(), x), 2.0, if on { s.tint } else { s.faint });
    let knob = Rect::from_center_size(pos2(x, r.center().y), vec2(20.0, 15.0));
    ui.painter().add(Shadow { offset: [0, 1], blur: 5, spread: 0, color: black(70) }.as_shape(knob, 7.5));
    ui.painter().rect_filled(knob, 7.5, if on { Color32::WHITE } else { grey(170) });
    *at != was
}

pub fn bar(ui: &mut Ui, part: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    let s = of(ui);
    ui.painter().rect_filled(r, 3.0, s.over);
    ui.painter().rect_filled(Rect::from_min_size(r.min, vec2((r.width() * part.clamp(0.0, 1.0)).max(6.0), 6.0)), 3.0, s.tint);
}

/// One line of text at most this wide, with the middle left out if it's too long.
pub fn fit(ui: &Ui, text: &str, font: FontId, c: Color32, wide: f32) -> std::sync::Arc<Galley> {
    let lay = |t: String| ui.painter().layout_no_wrap(t, font.clone(), c);
    let g = lay(text.into());
    if g.size().x <= wide { return g; }
    let v: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0, v.len());
    let cut = |n: usize| { let (a, b) = (n.div_ceil(2), n / 2); v[..a].iter().collect::<String>().trim_end().to_string() + "…" + v[v.len() - b..].iter().collect::<String>().trim_start() };
    while lo + 1 < hi { let m = (lo + hi) / 2; if lay(cut(m)).size().x <= wide { lo = m } else { hi = m } }
    lay(cut(lo))
}
pub fn soft(ui: &mut Ui, text: impl Into<String>) { let c = of(ui).soft; ui.add(Label::new(RichText::new(text).color(c).size(12.5)).wrap()); }
pub fn red(ui: &mut Ui, text: impl Into<String>) { let c = of(ui).red; ui.add(Label::new(RichText::new(text).color(c).size(12.5)).wrap()); }
pub fn title(ui: &mut Ui, text: impl Into<String>) { ui.add(Label::new(RichText::new(text).font(bold(15.0))).wrap()); }

/// A group of rows on a card, with a thin line between them.
pub struct Card { first: bool }
pub fn card(ui: &mut Ui, head: &str, inside: impl FnOnce(&mut Ui, &mut Card)) {
    if !head.is_empty() { ui.add_space(6.0); ui.horizontal(|ui| { ui.add_space(4.0); ui.label(RichText::new(head).font(bold(13.0))); }); }
    Frame::new().fill(of(ui).card).corner_radius(12).inner_margin(Margin::symmetric(14, 4)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        inside(ui, &mut Card { first: true });
    });
    ui.add_space(10.0);
}
impl Card {
    /// Anything that fills a whole row.
    pub fn free<R>(&mut self, ui: &mut Ui, inside: impl FnOnce(&mut Ui) -> R) -> R {
        if !self.first { let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover()); ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, of(ui).line)); }
        self.first = false;
        ui.add_space(8.0);
        let r = ui.scope(|ui| { ui.spacing_mut().item_spacing.y = 6.0; inside(ui) }).inner;
        ui.add_space(8.0);
        r
    }
    /// Words on the left, a control on the right.
    pub fn row<R>(&mut self, ui: &mut Ui, name: &str, more: &str, right: impl FnOnce(&mut Ui) -> R) -> R {
        self.free(ui, |ui| {
            let h = 28.0;
            ui.horizontal(|ui| {
                ui.set_min_height(h);
                // the control goes first, so that the words know how much room is left
                let out = ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let r = right(ui);
                    let left = ui.available_width();
                    ui.allocate_ui_with_layout(vec2(left.max(40.0), h), if more.is_empty() { Layout::left_to_right(Align::Center) } else { Layout::top_down(Align::Min) }, |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        if !name.is_empty() { ui.add(Label::new(name).truncate()); }
                        if !more.is_empty() { soft(ui, more); }
                    });
                    r
                });
                out.inner
            }).inner
        })
    }
}

/// A box to type in.
pub fn field(ui: &mut Ui, text: &mut String, hint: &str, wide: f32) -> Response {
    let s = of(ui);
    ui.add(TextEdit::singleline(text).hint_text(RichText::new(hint).color(s.faint)).desired_width(wide).font(plain(13.5)).frame(Frame::new().fill(ui.visuals().extreme_bg_color).stroke(Stroke::new(1.0, s.edge)).corner_radius(7).inner_margin(Margin::symmetric(8, 5))))
}
pub fn entered(ui: &Ui, r: &Response) -> bool { r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) }

/// Shows the chosen one, and all of them in a menu when it is clicked.
pub fn choice(ui: &mut Ui, now: &str, wide: f32, menu: impl FnOnce(&mut Ui)) -> Response {
    let s = of(ui);
    let g = fit(ui, now, plain(13.5), s.text, wide);
    let (r, a) = ui.allocate_exact_size(vec2(g.size().x + 36.0, 28.0), Sense::click());
    ui.painter().rect_filled(r, 14.0, if a.hovered() || Popup::is_id_open(ui.ctx(), Popup::default_response_id(&a)) { s.over } else { s.fill });
    ui.painter().galley(pos2(r.left() + 12.0, r.center().y - g.size().y / 2.0), g, s.text);
    icon(ui.painter(), Icon::Chevron, pos2(r.right() - 14.0, r.center().y), 13.0, s.soft);
    a.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, now));
    Popup::menu(&a).show(|ui| { ui.set_min_width(170.0); menu(ui) });
    a
}
/// A line in a menu, with a mark in front if it is the chosen one.
pub fn item(ui: &mut Ui, text: &str, chosen: Option<bool>) -> bool {
    let s = of(ui);
    let left = if chosen.is_some() { 26.0 } else { 10.0 };
    let g = fit(ui, text, plain(13.5), s.text, 300.0);
    let (r, a) = ui.allocate_exact_size(vec2(if ui.is_sizing_pass() { g.size().x + left + 14.0 } else { ui.available_width() }, 28.0), Sense::click());
    let lit = a.hovered() || a.has_focus();
    if lit { ui.painter().rect_filled(r, 6.0, s.tint); }
    let c = if lit { Color32::WHITE } else { s.text };
    if chosen == Some(true) { ui.painter().add(Shape::line([(-4.0, 0.5), (-1.0, 3.5), (4.5, -3.5)].iter().map(|&(x, y)| pos2(r.left() + 14.0 + x, r.center().y + y)).collect(), PathStroke::new(1.6, c))); }
    ui.painter().galley_with_override_text_color(pos2(r.left() + left, r.center().y - g.size().y / 2.0), g, c);
    a.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    if a.clicked() { ui.close(); }
    a.clicked()
}
pub fn split(ui: &mut Ui) { let (r, _) = ui.allocate_exact_size(vec2(if ui.is_sizing_pass() { 1.0 } else { ui.available_width() }, 9.0), Sense::hover()); ui.painter().hline(r.shrink2(vec2(8.0, 0.0)).x_range(), r.center().y, Stroke::new(1.0, of(ui).line)); }

/// What a page says when there is nothing on it.
pub fn nothing(ui: &mut Ui, i: Icon, head: &str, text: &str, more: impl FnOnce(&mut Ui)) {
    let r = ui.max_rect();
    ui.scope_builder(UiBuilder::new().max_rect(Rect::from_center_size(r.center(), vec2(360.0_f32.min(r.width()), 220.0))), |ui| ui.vertical_centered(|ui| {
        let (b, _) = ui.allocate_exact_size(vec2(54.0, 54.0), Sense::hover());
        let s = of(ui);
        icon(ui.painter(), i, b.center(), 46.0, s.faint);
        ui.label(RichText::new(head).font(bold(17.0)));
        ui.add(Label::new(RichText::new(text).color(s.soft)).wrap().halign(Align::Center));
        ui.add_space(6.0);
        more(ui);
    }));
}
/// A panel in the middle, over everything else. True if it should go: Esc, or a click beside it.
pub fn sheet(ctx: &Context, name: &str, wide: f32, inside: impl FnOnce(&mut Ui)) -> bool {
    let s = skin(ctx.global_style().visuals.dark_mode);
    Modal::new(Id::unique(name)).backdrop_color(black(90)).frame(Frame::new().fill(s.sheet).stroke(Stroke::new(1.0, s.edge)).corner_radius(18).inner_margin(20).shadow(ctx.global_style().visuals.window_shadow)).show(ctx, |ui| { ui.set_width(wide); inside(ui) }).should_close()
}
/// Buttons at the bottom of a sheet, the last one first.
pub fn ends(ui: &mut Ui, inside: impl FnOnce(&mut Ui)) { ui.add_space(6.0); ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), Layout::right_to_left(Align::Center), inside); }
