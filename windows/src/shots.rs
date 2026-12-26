//! For trying the app out without a window: `--shots FOLDER WIDTHxHEIGHT@SCALE light|dark STEP...`. Built only with `--features look`.
//! Steps: click X Y, twice X Y, right X Y, move X Y, drag X Y X Y, wheel Y, type TEXT, key NAME, take FILE, wait MS, shot NAME.
use crate::{App, Canvas, base::Post, install::Setup};
use egui::*;
use egui_wgpu::wgpu;
use splat_engine::gpu::Gpu;
use std::{path::PathBuf, time::{Duration, Instant}};

pub fn take(w: &[std::ffi::OsString]) {
    let w: Vec<String> = w.iter().map(|x| x.to_string_lossy().into_owned()).collect();
    let folder = PathBuf::from(&w[0]);
    let (size, scale) = w[1].split_once('@').unwrap();
    let k: f32 = scale.parse().unwrap();
    let (a, b) = size.split_once('x').unwrap();
    let (a, b): (f32, f32) = (a.parse().unwrap(), b.parse().unwrap());
    let px = [(a * k) as u32, (b * k) as u32];
    let theme = if w[2] == "dark" { Theme::Dark } else { Theme::Light };
    let setup = match std::env::var("SETUP").as_deref() { Ok("ask") => Setup::Ask("C:\\Users\\someone\\AppData\\Local\\Programs\\Splat Viewer".into()), Ok("remove") => Setup::Remove { tools: true }, _ => Setup::No };
    let (post, todo) = Post::new(|| {});
    let (g, ctx) = (Gpu::new(), Context::default());
    let mut app = App::new(g.clone(), post.clone(), &ctx, setup);
    let mut canvas = Canvas::new(&g, wgpu::TextureFormat::Rgba8Unorm);
    let t = g.dev.create_texture(&wgpu::TextureDescriptor { label: None, size: wgpu::Extent3d { width: px[0], height: px[1], depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rgba8Unorm, usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC, view_formats: &[] });
    let from = Instant::now();
    let mut frame = |events: Vec<Event>| {
        while let Ok(f) = todo.try_recv() { f(&mut app, &ctx); }
        let mut raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(a, b))), time: Some(from.elapsed().as_secs_f64()), events, focused: true, system_theme: Some(theme), max_texture_side: Some(8192), ..Default::default() };
        raw.viewports.get_mut(&ViewportId::ROOT).unwrap().native_pixels_per_point = Some(k);
        let out = ctx.run_ui(raw, |ui| app.ui(ui));
        app.stage.draw(&mut canvas.renderer);
        canvas.paint(&g, &ctx, out, px, Some(&t.create_view(&Default::default())));
    };
    let wait = |ms: u64, frame: &mut dyn FnMut(Vec<Event>)| { let end = Instant::now() + Duration::from_millis(ms); loop { frame(vec![]); if Instant::now() > end { break; } std::thread::sleep(Duration::from_millis(12)); } };
    wait(700, &mut frame);
    let press = |p: Pos2, button, pressed| Event::PointerButton { pos: p, button, pressed, modifiers: Modifiers::NONE };
    let mut at = pos2(5.0, 5.0);
    for s in &w[3..] {
        let (what, rest) = s.split_once(' ').unwrap_or((s, ""));
        let n: Vec<f32> = rest.split(' ').filter_map(|x| x.parse().ok()).collect();
        match what {
            "click" | "twice" | "right" => {
                at = pos2(n[0], n[1]);
                let b = if what == "right" { PointerButton::Secondary } else { PointerButton::Primary };
                frame(vec![Event::PointerMoved(at)]);
                for _ in 0..if what == "twice" { 2 } else { 1 } { frame(vec![press(at, b, true)]); frame(vec![press(at, b, false)]); }
                wait(250, &mut frame);
            }
            "move" => { at = pos2(n[0], n[1]); frame(vec![Event::PointerMoved(at)]); wait(200, &mut frame); }
            "drag" => { at = pos2(n[0], n[1]); frame(vec![Event::PointerMoved(at)]); frame(vec![press(at, PointerButton::Primary, true)]); for i in 1..=10 { at = pos2(n[0], n[1]).lerp(pos2(n[2], n[3]), i as f32 / 10.0); frame(vec![Event::PointerMoved(at)]); } frame(vec![press(at, PointerButton::Primary, false)]); wait(300, &mut frame); }
            "wheel" => { frame(vec![Event::MouseWheel { unit: MouseWheelUnit::Point, delta: vec2(0.0, n[0]), modifiers: Modifiers::NONE, phase: TouchPhase::Move, source: MouseWheelSource::Unknown }]); wait(400, &mut frame); }
            "type" => { frame(vec![Event::Text(rest.into())]); wait(100, &mut frame); }
            "key" => { let key = Key::from_name(rest).unwrap(); for pressed in [true, false] { frame(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }]); } wait(200, &mut frame); }
            "take" => { let p = PathBuf::from(rest); post.tell(move |a, _| a.take(&p)); wait(200, &mut frame); }
            "wait" => wait(n[0] as u64, &mut frame),
            "shot" => {
                let row = (px[0] * 4).div_ceil(256) * 256;
                let b = g.dev.create_buffer(&wgpu::BufferDescriptor { label: None, size: (row * px[1]) as u64, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
                let mut e = g.dev.create_command_encoder(&Default::default());
                e.copy_texture_to_buffer(t.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &b, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } }, t.size());
                g.que.submit([e.finish()]);
                b.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
                let _ = g.dev.poll(wgpu::PollType::wait_indefinitely());
                let v: Vec<u8> = b.slice(..).get_mapped_range().unwrap().chunks(row as usize).flat_map(|r| r[..px[0] as usize * 4].chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect::<Vec<_>>()).collect();
                image::RgbImage::from_raw(px[0], px[1], v).unwrap().save(folder.join(format!("{rest}.png"))).unwrap();
            }
            x => panic!("{x}?"),
        }
    }
    let _ = at;
}
