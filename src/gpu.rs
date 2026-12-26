//! Drawing. Splats go on from the nearest to the furthest, and places that are already solid are skipped.
use crate::load::{self, Cloud, Sheen, Splat};
use crate::lut::Lut;
use crate::order::Look;
use futures_lite::future::block_on;
use rayon::prelude::*;
use std::sync::Arc;
use wgpu::*;

#[derive(Clone)]
pub struct Gpu { pub instance: Instance, pub adapter: Adapter, pub dev: Device, pub que: Queue }

impl Gpu {
    pub fn new() -> Gpu {
        // On Windows Vulkan is the quicker of the two, and DirectX 12 is there where Vulkan isn't.
        let ways: &[Backends] = if cfg!(windows) { &[Backends::VULKAN, Backends::DX12] } else { &[Backends::PRIMARY] };
        ways.iter().find_map(|&w| Gpu::with(w)).expect("a graphics card that can draw splats")
    }
    fn with(backends: Backends) -> Option<Gpu> {
        let instance = Instance::new(InstanceDescriptor { backends, ..InstanceDescriptor::new_without_display_handle() });
        let adapter = block_on(instance.request_adapter(&RequestAdapterOptions { power_preference: PowerPreference::HighPerformance, ..Default::default() })).ok()?;
        let (dev, que) = block_on(adapter.request_device(&DeviceDescriptor { required_limits: adapter.limits(), required_features: adapter.features() & Features::INDIRECT_FIRST_INSTANCE, ..Default::default() })).ok()?;
        Some(Gpu { instance, adapter, dev, que })
    }
}

/// A splat scene on the graphics card, with what the sorter and the pointer need in ordinary memory.
pub struct Scene { pub at: Arc<Vec<[f32; 4]>>, pub opacity: Arc<Vec<u8>>, pub info: serde_json::Value, splats: Buffer, sheen: Buffer, order: Buffer, dots: Buffer, sums: Buffer, list: Buffer, shiny: bool }

impl Scene {
    pub fn new(g: &Gpu, c: Cloud) -> Scene {
        let place = load::tidy(&c);
        let n = place.len().max(1) as u64;
        let buf = |size, usage| g.dev.create_buffer(&BufferDescriptor { label: None, size, usage, mapped_at_creation: false });
        let shiny = !c.sheen.is_empty();
        let store = BufferUsages::STORAGE | BufferUsages::COPY_DST;
        let s = Scene {
            at: Arc::new(place.par_iter().map(|&i| { let s = &c.splats[i as usize]; [s.at[0], s.at[1], s.at[2], s.reach()] }).collect()),
            opacity: Arc::new(place.par_iter().map(|&i| (c.splats[i as usize].opacity() * 255.0) as u8).collect()),
            info: c.info, splats: buf(n * 32, store), sheen: buf(if shiny { n * 48 } else { 48 }, store), order: buf(n * 4, store), dots: buf(n * 32, BufferUsages::STORAGE), sums: buf(n.div_ceil(256) * 4, store), list: buf((n + 1024) * 4, BufferUsages::STORAGE), shiny,
        };
        const LOT: usize = 262_144;
        for (k, p) in place.chunks(LOT).enumerate() {
            let v: Vec<Splat> = p.par_iter().map(|&i| c.splats[i as usize]).collect();
            g.que.write_buffer(&s.splats, (k * LOT * 32) as u64, bytemuck::cast_slice(&v));
            if shiny { let v: Vec<Sheen> = p.par_iter().map(|&i| c.sheen[i as usize]).collect(); g.que.write_buffer(&s.sheen, (k * LOT * 48) as u64, bytemuck::cast_slice(&v)); }
            g.que.submit([]);
            if k % 4 == 3 { let _ = g.dev.poll(PollType::wait_indefinitely()); }
        }
        let _ = g.dev.poll(PollType::wait_indefinitely());
        s
    }
    pub fn set_order(&self, g: &Gpu, order: &[u32]) { g.que.write_buffer(&self.order, 0, bytemuck::cast_slice(order)); }
}

/// How one picture is drawn. `f` is the lens in pixels across the full picture; `share` is how much of the full resolution to use.
#[derive(Clone, Copy)]
pub struct How { pub f: f32, pub share: f32, pub finest: f32, pub light: f32, pub look: f32, /// how much of the LUT, 0 to 1
    pub back: f32, /// how solid a place must be before nothing more is drawn behind it
    pub solid: f32, /// leave out what the picture before this one did not show (for moving pictures)
    pub skip: bool }

struct Ties { make: BindGroup, close: [BindGroup; 2], dots: BindGroup, mask: BindGroup }
pub struct Painter { size: (u32, u32), pic: TextureView, solid: TextureView, view: Buffer, old: Buffer, tiles: Buffer, lots: Buffer, corners: Buffer, make: ComputePipeline, add_up: ComputePipeline, close_up: ComputePipeline, tile_up: ComputePipeline, dots: RenderPipeline, full: RenderPipeline, show: RenderPipeline, sampler: Sampler, ties: Option<Ties>, cube: TextureView, last: BindGroup, tiling: BindGroup, before: Option<[[f32; 4]; 7]> }

/// The picture is drawn in lots, nearest first, with a check for solid places after each.
const LOTS: u32 = 6;

/// The colours of a look, for the graphics card.
pub fn cube(g: &Gpu, l: &Lut) -> TextureView {
    let size = Extent3d { width: l.size, height: l.size, depth_or_array_layers: l.size };
    let t = g.dev.create_texture(&TextureDescriptor { label: None, size, mip_level_count: 1, sample_count: 1, dimension: TextureDimension::D3, format: TextureFormat::Rgba32Float, usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST, view_formats: &[] });
    let v: Vec<[f32; 4]> = l.to.iter().map(|c| [c[0], c[1], c[2], 1.0]).collect();
    g.que.write_texture(t.as_image_copy(), bytemuck::cast_slice(&v), TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(l.size * 16), rows_per_image: Some(l.size) }, size);
    t.create_view(&Default::default())
}

fn targets(g: &Gpu, (w, h): (u32, u32)) -> (TextureView, TextureView) {
    let t = |format, usage| g.dev.create_texture(&TextureDescriptor { label: None, size: Extent3d { width: w, height: h, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1, dimension: TextureDimension::D2, format, usage, view_formats: &[] }).create_view(&Default::default());
    let both = TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING;
    (t(TextureFormat::Rgba16Float, both), t(TextureFormat::Depth32Float, both))
}

impl Painter {
    pub fn new(g: &Gpu, format: TextureFormat, size: (u32, u32)) -> Painter {
        let d = &g.dev;
        let m = d.create_shader_module(ShaderModuleDescriptor { label: None, source: ShaderSource::Wgsl(include_str!("draw.wgsl").into()) });
        let under = BlendComponent { src_factor: BlendFactor::OneMinusDstAlpha, dst_factor: BlendFactor::One, operation: BlendOperation::Add };
        let depth = |write, compare| Some(DepthStencilState { format: TextureFormat::Depth32Float, depth_write_enabled: Some(write), depth_compare: Some(compare), stencil: Default::default(), bias: Default::default() });
        let pipe = |vs: &str, fs: &str, target: Option<(TextureFormat, Option<BlendState>)>, topology, depth_stencil| d.create_render_pipeline(&RenderPipelineDescriptor {
            label: None, layout: None, vertex: VertexState { module: &m, entry_point: Some(vs), compilation_options: Default::default(), buffers: &[] }, primitive: PrimitiveState { topology, ..Default::default() }, depth_stencil, multisample: Default::default(),
            fragment: Some(FragmentState { module: &m, entry_point: Some(fs), compilation_options: Default::default(), targets: &target.map(|(format, blend)| Some(ColorTargetState { format, blend, write_mask: ColorWrites::ALL })).into_iter().collect::<Vec<_>>() }), multiview_mask: None, cache: None });
        let compute = |name: &str| d.create_compute_pipeline(&ComputePipelineDescriptor { label: None, layout: None, module: &m, entry_point: Some(name), compilation_options: Default::default(), cache: None });
        let (make, add_up, close_up, tile_up) = (compute("make"), compute("add_up"), compute("close_up"), compute("tile_up"));
        let dots = pipe("dot_v", "dot_f", Some((TextureFormat::Rgba16Float, Some(BlendState { color: under, alpha: under }))), PrimitiveTopology::TriangleList, depth(false, CompareFunction::Greater));
        let full = pipe("full_v", "full_f", None, PrimitiveTopology::TriangleList, depth(true, CompareFunction::Greater));
        let show = pipe("all_v", "show_f", Some((format, None)), PrimitiveTopology::TriangleList, None);
        let buf = |size, usage| d.create_buffer(&BufferDescriptor { label: None, size, usage: usage | BufferUsages::COPY_DST, mapped_at_creation: false });
        let (view, old, lots) = (buf(112, BufferUsages::UNIFORM), buf(112, BufferUsages::UNIFORM), buf(LOTS as u64 * 20, BufferUsages::STORAGE | BufferUsages::INDIRECT));
        let corners = buf(12_288, BufferUsages::INDEX);
        g.que.write_buffer(&corners, 0, bytemuck::cast_slice(&(0..1024u16).flat_map(|i| [0, 1, 2, 2, 1, 3].map(|c| i * 4 + c)).collect::<Vec<u16>>()));
        let sampler = d.create_sampler(&SamplerDescriptor { mag_filter: FilterMode::Linear, min_filter: FilterMode::Linear, ..Default::default() });
        let (pic, solid) = targets(g, size);
        let tiles = Self::tiles(g, size);
        let cube = cube(g, &Lut { size: 2, to: vec![[0.0; 3]; 8] }); // not used until there is a look
        let (last, tiling) = Self::plain_ties(g, &show, &tile_up, &pic, &solid, &sampler, &view, &tiles, &cube);
        Painter { size, pic, solid, view, old, tiles, lots, corners, make, add_up, close_up, tile_up, dots, full, show, sampler, ties: None, cube, last, tiling, before: None }
    }
    fn tiles(g: &Gpu, (w, h): (u32, u32)) -> Buffer { g.dev.create_buffer(&BufferDescriptor { label: None, size: (w.div_ceil(8) * h.div_ceil(8) * 4) as u64, usage: BufferUsages::STORAGE, mapped_at_creation: false }) }
    #[allow(clippy::too_many_arguments)]
    fn plain_ties(g: &Gpu, show: &RenderPipeline, tile_up: &ComputePipeline, pic: &TextureView, solid: &TextureView, sampler: &Sampler, view: &Buffer, tiles: &Buffer, cube: &TextureView) -> (BindGroup, BindGroup) {
        (tie(g, &show.get_bind_group_layout(0), &[(0, BindingResource::TextureView(pic)), (1, BindingResource::Sampler(sampler)), (2, view.as_entire_binding()), (8, BindingResource::TextureView(cube))]),
         tie(g, &tile_up.get_bind_group_layout(0), &[(2, view.as_entire_binding()), (6, BindingResource::TextureView(solid)), (7, tiles.as_entire_binding())]))
    }
    /// Call `show_scene` again afterwards.
    pub fn resize(&mut self, g: &Gpu, size: (u32, u32)) {
        self.size = size;
        (self.pic, self.solid) = targets(g, size);
        self.tiles = Self::tiles(g, size);
        self.before = None;
        self.tie_up(g);
    }
    fn tie_up(&mut self, g: &Gpu) { (self.last, self.tiling) = Self::plain_ties(g, &self.show, &self.tile_up, &self.pic, &self.solid, &self.sampler, &self.view, &self.tiles, &self.cube); }
    pub fn set_cube(&mut self, g: &Gpu, c: TextureView) { self.cube = c; self.tie_up(g); }
    pub fn show_scene(&mut self, g: &Gpu, s: &Scene) {
        let b = |b: &'_ Buffer| b.clone();
        let (view, old, tiles, lots, dots, sums, list) = (b(&self.view), b(&self.old), b(&self.tiles), b(&self.lots), b(&s.dots), b(&s.sums), b(&s.list));
        self.before = None;
        self.ties = Some(Ties {
            make: tie(g, &self.make.get_bind_group_layout(0), &[(0, view.as_entire_binding()), (1, s.splats.as_entire_binding()), (2, s.sheen.as_entire_binding()), (3, s.order.as_entire_binding()), (4, dots.as_entire_binding()), (5, tiles.as_entire_binding()), (6, old.as_entire_binding()), (7, sums.as_entire_binding())]),
            close: [
                tie(g, &self.add_up.get_bind_group_layout(0), &[(0, view.as_entire_binding()), (1, sums.as_entire_binding()), (2, lots.as_entire_binding()), (4, list.as_entire_binding())]),
                tie(g, &self.close_up.get_bind_group_layout(0), &[(0, view.as_entire_binding()), (1, sums.as_entire_binding()), (3, dots.as_entire_binding()), (4, list.as_entire_binding())]),
            ],
            dots: tie(g, &self.dots.get_bind_group_layout(1), &[(0, view.as_entire_binding()), (1, dots.as_entire_binding()), (2, list.as_entire_binding())]),
            mask: tie(g, &self.full.get_bind_group_layout(0), &[(0, BindingResource::TextureView(&self.pic)), (2, view.as_entire_binding()), (3, lots.as_entire_binding()), (4, dots.as_entire_binding()), (5, list.as_entire_binding())]),
        });
    }
    /// Let go of the scene, so that its memory can be used again.
    pub fn clear_scene(&mut self) { self.ties = None; self.before = None; }
    pub fn paint(&mut self, g: &Gpu, scene: Option<&Scene>, count: u32, l: &Look, how: &How, to: &TextureView) {
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        let (pw, ph) = ((w * how.share).round(), (h * how.share).round());
        let v = |a: glam::Vec3, k: f32| [a.x, a.y, a.z, k];
        let u = [v(l.eye, count as f32), v(l.right, how.f / (w * 0.5)), v(l.up, how.f / (h * 0.5)), v(l.ahead, how.f * pw / w), [how.finest, scene.is_some_and(|s| s.shiny) as u32 as f32, how.light, pw / w], [how.back, pw, ph, 0.0], [how.solid, how.look, 0.0, 0.0]];
        let mut old = self.before.filter(|_| how.skip).unwrap_or_default();
        if old[3] != [0.0; 4] { old[5][3] = 1.0; }
        g.que.write_buffer(&self.view, 0, bytemuck::cast_slice(&u));
        g.que.write_buffer(&self.old, 0, bytemuck::cast_slice(&old));
        let mut e = g.dev.create_command_encoder(&Default::default());
        let pass = |view, load| Some(RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: Operations { load, store: StoreOp::Store } });
        if let (Some(t), Some(s), 1..) = (&self.ties, scene, count) {
            e.clear_buffer(&s.sums, 0, None);
            let blocks = count.div_ceil(256);
            { let mut p = e.begin_compute_pass(&Default::default());
              p.set_pipeline(&self.make); p.set_bind_group(0, &t.make, &[]); p.dispatch_workgroups(blocks, 1, 1); }
            { let mut p = e.begin_compute_pass(&Default::default());
              p.set_pipeline(&self.add_up); p.set_bind_group(0, &t.close[0], &[]); p.dispatch_workgroups(1, 1, 1); }
            { let mut p = e.begin_compute_pass(&Default::default());
              p.set_pipeline(&self.close_up); p.set_bind_group(0, &t.close[1], &[]); p.dispatch_workgroups(blocks.div_ceil(64), 1, 1); }
            for k in 0..LOTS {
                let solid = |load| Some(RenderPassDepthStencilAttachment { view: &self.solid, depth_ops: Some(Operations { load, store: StoreOp::Store }), stencil_ops: None });
                { let mut r = e.begin_render_pass(&RenderPassDescriptor { label: None, color_attachments: &[pass(&self.pic, if k == 0 { LoadOp::Clear(Color::TRANSPARENT) } else { LoadOp::Load })], depth_stencil_attachment: solid(if k == 0 { LoadOp::Clear(0.0) } else { LoadOp::Load }), timestamp_writes: None, occlusion_query_set: None, multiview_mask: None });
                  r.set_viewport(0.0, 0.0, pw, ph, 0.0, 1.0); r.set_pipeline(&self.dots); r.set_bind_group(1, &t.dots, &[]); r.set_index_buffer(self.corners.slice(..), IndexFormat::Uint16); r.draw_indexed_indirect(&self.lots, k as u64 * 20); }
                let mut r = e.begin_render_pass(&RenderPassDescriptor { label: None, color_attachments: &[], depth_stencil_attachment: solid(LoadOp::Load), timestamp_writes: None, occlusion_query_set: None, multiview_mask: None });
                r.set_viewport(0.0, 0.0, pw, ph, 0.0, 1.0); r.set_pipeline(&self.full); r.set_bind_group(0, &t.mask, &[]); r.draw(0..3, k..k + 1);
            }
            { let mut p = e.begin_compute_pass(&Default::default()); p.set_pipeline(&self.tile_up); p.set_bind_group(0, &self.tiling, &[]); p.dispatch_workgroups((pw as u32).div_ceil(64), (ph as u32).div_ceil(64), 1); }
            self.before = Some(u);
        } else { e.begin_render_pass(&RenderPassDescriptor { label: None, color_attachments: &[pass(&self.pic, LoadOp::Clear(Color::TRANSPARENT))], depth_stencil_attachment: None, timestamp_writes: None, occlusion_query_set: None, multiview_mask: None }); }
        { let mut r = e.begin_render_pass(&RenderPassDescriptor { label: None, color_attachments: &[pass(to, LoadOp::Clear(Color::BLACK))], depth_stencil_attachment: None, timestamp_writes: None, occlusion_query_set: None, multiview_mask: None }); r.set_pipeline(&self.show); r.set_bind_group(0, &self.last, &[]); r.draw(0..3, 0..1); }
        g.que.submit([e.finish()]);
    }
}

fn tie(g: &Gpu, layout: &BindGroupLayout, all: &[(u32, BindingResource)]) -> BindGroup {
    let entries: Vec<_> = all.iter().map(|(binding, r)| BindGroupEntry { binding: *binding, resource: r.clone() }).collect();
    g.dev.create_bind_group(&BindGroupDescriptor { label: None, layout, entries: &entries })
}

/// Takes pictures off screen.
pub struct Studio { pub painter: Painter, t: Texture, b: Buffer, size: (u32, u32), row: u32 }
impl Studio {
    pub fn new(g: &Gpu, s: &Scene, (w, h): (u32, u32)) -> Studio {
        let mut painter = Painter::new(g, TextureFormat::Rgba8Unorm, (w, h));
        painter.show_scene(g, s);
        let t = g.dev.create_texture(&TextureDescriptor { label: None, size: Extent3d { width: w, height: h, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1, dimension: TextureDimension::D2, format: TextureFormat::Rgba8Unorm, usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC, view_formats: &[] });
        let row = (w * 4).div_ceil(256) * 256;
        let b = g.dev.create_buffer(&BufferDescriptor { label: None, size: (row * h) as u64, usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST, mapped_at_creation: false });
        Studio { painter, t, b, size: (w, h), row }
    }
    /// The pixels (RGB) of one picture. The scene's order must be set first.
    pub fn shoot(&mut self, g: &Gpu, s: &Scene, count: u32, l: &Look, how: &How) -> Vec<u8> {
        let (w, h) = self.size;
        self.painter.paint(g, Some(s), count, l, how, &self.t.create_view(&Default::default()));
        let mut e = g.dev.create_command_encoder(&Default::default());
        e.copy_texture_to_buffer(self.t.as_image_copy(), TexelCopyBufferInfo { buffer: &self.b, layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(self.row), rows_per_image: None } }, Extent3d { width: w, height: h, depth_or_array_layers: 1 });
        g.que.submit([e.finish()]);
        self.b.slice(..).map_async(MapMode::Read, |r| r.unwrap());
        let _ = g.dev.poll(PollType::wait_indefinitely());
        let out = { let m = self.b.slice(..).get_mapped_range().unwrap(); m.chunks(self.row as usize).flat_map(|r| r[..w as usize * 4].chunks(4).flat_map(|p| [p[0], p[1], p[2]])).collect() };
        self.b.unmap();
        out
    }
}
