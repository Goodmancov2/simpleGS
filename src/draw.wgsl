struct Splat { p: vec3f, size: u32, rest: vec4u };
struct Dot { p: vec3f, a: u32, b: vec4u };
// right/up/ahead: directions, with f/half-width, f/half-height and f in pixels in w; eye.w: number of splats
// how: 1 / faintest part drawn, has sheen, brightness, share of the picture in use; back: grey behind everything, width and height in pixels, hide hidden splats; solid: how solid is solid enough, how much of the look (LUT) to use
struct View { eye: vec4f, right: vec4f, up: vec4f, ahead: vec4f, how: vec4f, back: vec4f, solid: vec4f };
@group(0) @binding(0) var<uniform> v: View;
@group(0) @binding(1) var<storage, read> splats: array<Splat>;
@group(0) @binding(2) var<storage, read> sheen: array<u32>;
@group(0) @binding(3) var<storage, read> order: array<u32>;
@group(0) @binding(4) var<storage, read_write> made: array<Dot>;
// The picture before this one: how far off each 8 x 8 tile was solid (0.01 / metres, 0 where it was not), and from where.
@group(0) @binding(5) var<storage, read> tiles: array<f32>;
@group(0) @binding(6) var<uniform> old: View;
@group(0) @binding(7) var<storage, read_write> counts: array<atomic<u32>>;
fn hidden(at: vec3f, wide: f32) -> bool {
    if old.back.w < 0.5 { return false; }
    let d = at - old.eye.xyz; let z = dot(d, old.ahead.xyz); if z < 0.05 { return false; }
    let size = old.back.yz; let c = (vec2f(dot(d, old.right.xyz) * old.right.w, -dot(d, old.up.xyz) * old.up.w) / z * 0.5 + 0.5) * size; let r = wide * old.ahead.w / z + 6.0;
    let lo = vec2i(floor((c - r) / 8.0)); let hi = vec2i(floor((c + r) / 8.0)); let most = vec2i(ceil(size / 8.0));
    if any(lo < vec2i(0)) || any(hi >= most) || any(hi - lo > vec2i(5)) { return false; }
    for (var y = lo.y; y <= hi.y; y++) { for (var x = lo.x; x <= hi.x; x++) { if tiles[y * most.x + x] < 0.01 / (z * 0.99 - wide) { return false; } } }
    return true;
}

fn part(i: u32, k: u32) -> f32 { let o = i * 48u + k; return f32(extractBits(i32(sheen[o >> 2u]), (o & 3u) * 8u, 8u)) / 127.0; }
fn term(i: u32, j: u32) -> vec3f { return vec3f(part(i, j * 3u), part(i, j * 3u + 1u), part(i, j * 3u + 2u)); }
fn shine(i: u32, d: vec3f) -> vec3f {
    let x = d.x; let y = d.y; let z = d.z; let xx = x * x; let yy = y * y; let zz = z * z; let A = 0.4886025; let B = 1.0925484;
    var c = term(i, 0u) * (-A * y) + term(i, 1u) * (A * z) + term(i, 2u) * (-A * x);
    c += term(i, 3u) * (B * x * y) + term(i, 4u) * (-B * y * z) + term(i, 5u) * (0.31539157 * (2.0 * zz - xx - yy)) + term(i, 6u) * (-B * x * z) + term(i, 7u) * (0.5462742 * (xx - yy));
    c += term(i, 8u) * (-0.5900436 * y * (3.0 * xx - yy)) + term(i, 9u) * (2.8906114 * x * y * z) + term(i, 10u) * (-0.4570458 * y * (4.0 * zz - xx - yy)) + term(i, 11u) * (0.37317633 * z * (2.0 * zz - 3.0 * xx - 3.0 * yy));
    return c + term(i, 12u) * (-0.4570458 * x * (4.0 * zz - xx - yy)) + term(i, 13u) * (1.4453057 * z * (xx - yy)) + term(i, 14u) * (-0.5900436 * x * (xx - 3.0 * yy));
}

// Each splat in view becomes a flat patch facing the eye, at least about a pixel wide, with its colour from this side.
@compute @workgroup_size(256) fn make(@builtin(global_invocation_id) id: vec3u) {
    if f32(id.x) >= v.eye.w { return; }
    var o: Dot; o.p = vec3f(0.0, 0.0, -1.0);
    let i = order[id.x]; let s = splats[i]; let d = s.p - v.eye.xyz; let p = vec3f(dot(d, v.right.xyz), dot(d, v.up.xyz), dot(d, v.ahead.xyz));
    if p.z < 0.02 { made[id.x] = o; return; }
    let sxy = unpack2x16float(s.size); let za = unpack2x16float(s.rest.x); let rg = unpack2x16float(s.rest.y); let size = vec3f(sxy, za.x);
    let q3 = vec3f(unpack2x16snorm(s.rest.z).y, unpack2x16snorm(s.rest.w)); let qw = sqrt(max(1.0 - dot(q3, q3), 0.0));
    let len = length(p); let m = p / len; let e0 = select(vec3f(0.0, 0.0, 1.0), vec3f(1.0, 0.0, 0.0), abs(m.z) > 0.7); let e = normalize(e0 - m * dot(e0, m)); let g = cross(m, e);
    // the splat's own axes seen from each of the patch's two directions
    let we = v.right.xyz * e.x + v.up.xyz * e.y + v.ahead.xyz * e.z; let wg = v.right.xyz * g.x + v.up.xyz * g.y + v.ahead.xyz * g.z;
    let ue = size * (we + 2.0 * cross(cross(we, q3) + qw * we, q3)); let ug = size * (wg + 2.0 * cross(cross(wg, q3) + qw * wg, q3));
    var xx = dot(ue, ue); let xy = dot(ue, ug); var yy = dot(ug, ug);
    let was = max(xx * yy - xy * xy, 0.0); let px = len * pow(max(m.z, 0.2), 1.5) / v.ahead.w; let soft = 0.3 * px * px; xx += soft; yy += soft;
    let a = za.y * min(sqrt(was / (xx * yy - xy * xy)), 1.0);
    let mid = (xx + yy) * 0.5; let half = (xx - yy) * 0.5; let k = sqrt(half * half + xy * xy); let l1 = mid + k; let l2 = max(mid - k, 1e-14);
    var t = select(vec2f(0.0, 1.0), vec2f(1.0, 0.0), xx >= yy); if abs(xy) > 1e-6 * mid { t = normalize(select(vec2f(xy, l1 - xx), vec2f(l1 - yy, xy), xx >= yy)); }
    if a * v.how.x < 1.05 { made[id.x] = o; return; }
    let r = min(sqrt(2.0 * log(a * v.how.x)), 3.0); let e2 = (e * t.x + g * t.y) * (sqrt(l1) * r); let g2 = (g * t.x - e * t.y) * (sqrt(l2) * r);
    if hidden(s.p, sqrt(l1) * r) { made[id.x] = o; return; } atomicAdd(&counts[id.x >> 8u], 1u);
    var c = vec3f(rg, unpack2x16float(s.rest.z).x); if v.how.y > 0.5 { c += shine(i, d / len); } c = max(c, vec3f(0.0));
    o.p = p; o.a = pack2x16float(e2.xy); o.b = vec4u(pack2x16float(vec2f(e2.z, g2.x)), pack2x16float(g2.yz), pack2x16float(c.rg), pack2x16float(vec2f(c.b, a))); made[id.x] = o;
}

// Close the gaps left by hidden splats, keeping the order, and share the rest out into lots.
// Patches go to the graphics card in packs of 1024: far quicker than one by one.
struct Draw { corners: u32, packs: u32, corner: u32, base: i32, first: u32 };
@group(0) @binding(0) var<uniform> pv: View;
@group(0) @binding(1) var<storage, read_write> sums: array<u32>;
@group(0) @binding(2) var<storage, read_write> lots: array<Draw>;
@group(0) @binding(3) var<storage, read> all: array<Dot>;
@group(0) @binding(4) var<storage, read_write> list: array<u32>;
@compute @workgroup_size(1) fn add_up() {
    var t = 0u; let n = (u32(pv.eye.w) + 255u) >> 8u; for (var i = 0u; i < n; i++) { let c = sums[i]; sums[i] = t; t += c; }
    let k = arrayLength(&lots); let packs = (t + 1023u) >> 10u; var from_ = 0u;
    for (var i = 0u; i < k; i++) { let to = select(u32(f32(packs) * pow(f32(i + 1u) / f32(k), 1.4)), packs, i + 1u == k); lots[i] = Draw(6144u, to - from_, 0u, 0, from_); from_ = to; }
    for (var i = t; i < packs << 10u; i++) { list[i] = 0xffffffffu; }
}
@compute @workgroup_size(64) fn close_up(@builtin(global_invocation_id) id: vec3u) {
    let n = u32(pv.eye.w); let a = id.x * 256u; if a >= n { return; } var o = sums[id.x]; for (var i = a; i < min(a + 256u, n); i++) { if all[i].p.z > 0.0 { list[o] = i; o++; } }
}

@group(1) @binding(0) var<uniform> w: View;
@group(1) @binding(1) var<storage, read> dots: array<Dot>;
@group(1) @binding(2) var<storage, read> picked: array<u32>;
struct Out { @builtin(position) at: vec4f, @location(0) uv: vec2f, @location(1) @interpolate(flat) ink: vec4f };
@vertex fn dot_v(@builtin(vertex_index) n: u32, @builtin(instance_index) pack: u32) -> Out {
    var o: Out; let i = picked[(pack << 10u) + (n >> 2u)]; if i == 0xffffffffu { o.at = vec4f(2.0, 2.0, 2.0, 1.0); return o; } let d = dots[i];
    let xy = unpack2x16float(d.a); let zx = unpack2x16float(d.b.x); let yz = unpack2x16float(d.b.y); let c0 = unpack2x16float(d.b.z); let c1 = unpack2x16float(d.b.w);
    let q = vec2f(f32(n & 1u), f32((n >> 1u) & 1u)) * 2.0 - 1.0; let p = d.p + vec3f(xy, zx.x) * q.x + vec3f(zx.y, yz) * q.y;
    o.at = vec4f(p.x * w.right.w, p.y * w.up.w, 0.01, p.z); o.uv = q * min(sqrt(2.0 * log(c1.y * w.how.x)), 3.0); o.ink = vec4f(c0, c1); return o;
}
@fragment fn dot_f(i: Out) -> @location(0) vec4f {
    let e = dot(i.uv, i.uv); let a = select(0.0, i.ink.a * exp(-0.5 * e), e < min(9.0, 2.0 * log(i.ink.a * w.how.x))); return vec4f(i.ink.rgb * a, a);
}

@group(0) @binding(0) var pic: texture_2d<f32>;
@group(0) @binding(1) var smooth_: sampler;
@group(0) @binding(2) var<uniform> u: View;
@vertex fn all_v(@builtin(vertex_index) n: u32) -> @builtin(position) vec4f { return vec4f(f32((n << 1u) & 2u) * 2.0 - 1.0, f32(n & 2u) * 2.0 - 1.0, 0.0, 1.0); }
// Where the picture is already solid, nothing further back needs drawing. Marks those places with how far off that was.
@group(0) @binding(3) var<storage, read> done: array<Draw>;
@group(0) @binding(4) var<storage, read> dots2: array<Dot>;
@group(0) @binding(5) var<storage, read> picked2: array<u32>;
@vertex fn full_v(@builtin(vertex_index) n: u32, @builtin(instance_index) k: u32) -> @builtin(position) vec4f {
    var z = 0.02; let end = (done[k].first + done[k].packs) << 10u; if end > 0u { var i = picked2[end - 1u]; if i == 0xffffffffu { i = picked2[end - 1024u]; } z = dots2[i].p.z; }
    return vec4f(f32((n << 1u) & 2u) * 2.0 - 1.0, f32(n & 2u) * 2.0 - 1.0, 0.01 / z, 1.0);
}
@fragment fn full_f(@builtin(position) at: vec4f) { if textureLoad(pic, vec2i(at.xy), 0).a < u.solid.x { discard; } }
@group(0) @binding(6) var solid: texture_depth_2d;
@group(0) @binding(7) var<storage, read_write> tile: array<f32>;
@compute @workgroup_size(8, 8) fn tile_up(@builtin(global_invocation_id) id: vec3u) {
    let size = vec2u(u.back.yz); let most = (size + 7u) / 8u; if any(id.xy >= most) { return; } var m = 1.0;
    for (var y = 0u; y < 8u; y++) { for (var x = 0u; x < 8u; x++) { m = min(m, textureLoad(solid, min(id.xy * 8u + vec2u(x, y), size - 1u), 0)); } } tile[id.y * most.x + id.x] = m;
}
@group(0) @binding(8) var cube: texture_3d<f32>;
// What the look turns a colour into: between the points of its cube, in the pyramid the colour lies in (as src/lut.rs).
fn look(c: vec3f) -> vec3f {
    let x = c * (f32(textureDimensions(cube).x) - 1.0); let i = min(vec3i(x), vec3i(textureDimensions(cube)) - 2); let f = x - vec3f(i);
    let a = select(select(vec3i(0, 0, 1), vec3i(0, 1, 0), f.y >= f.z), vec3i(1, 0, 0), f.x >= f.y && f.x >= f.z);
    let b = vec3i(1) - select(select(vec3i(0, 0, 1), vec3i(0, 1, 0), f.y < f.z && f.y < f.x), vec3i(1, 0, 0), f.x < f.y && f.x < f.z);
    let hi = max(f.x, max(f.y, f.z)); let lo = min(f.x, min(f.y, f.z)); let mid = f.x + f.y + f.z - hi - lo;
    return textureLoad(cube, i, 0).rgb * (1.0 - hi) + textureLoad(cube, i + a, 0).rgb * (hi - mid) + textureLoad(cube, i + b, 0).rgb * (mid - lo) + textureLoad(cube, i + 1, 0).rgb * lo;
}
@fragment fn show_f(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(pic)); var c: vec4f;
    if u.how.w > 0.999 { c = textureLoad(pic, vec2i(at.xy), 0); } else { c = textureSampleLevel(pic, smooth_, min(at.xy * u.how.w, size * u.how.w - 0.5) / size, 0.0); }
    var rgb = clamp(select(c.rgb + u.back.x * (1.0 - c.a), c.rgb / c.a, c.a > u.solid.x) * u.how.z, vec3f(0.0), vec3f(1.0));
    if u.solid.y > 0.0 { rgb = mix(rgb, look(rgb), u.solid.y); }
    let n = fract(52.9829189 * fract(dot(floor(at.xy), vec2f(0.06711056, 0.00583715)))) - 0.5;
    return vec4f(clamp(rgb + n / 255.0, vec3f(0.0), vec3f(1.0)), 1.0);
}
