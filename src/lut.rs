//! Reads colour looks (.cube files, as DaVinci Resolve, Photoshop and cameras use them).
use std::path::Path;

/// A cube of colours, red changing fastest: what each colour turns into.
#[derive(Debug)]
pub struct Lut { pub size: u32, pub to: Vec<[f32; 3]> }

/// A curve per colour, and the values that its first and last point stand for.
struct Curve { points: Vec<[f32; 3]>, low: [f32; 3], high: [f32; 3] }
impl Curve {
    fn at(&self, c: [f32; 3]) -> [f32; 3] {
        let last = (self.points.len() - 1) as f32;
        std::array::from_fn(|k| {
            let x = ((c[k] - self.low[k]) / (self.high[k] - self.low[k])).clamp(0.0, 1.0) * last;
            let i = (x as usize).min(self.points.len() - 2);
            self.points[i][k] + (self.points[i + 1][k] - self.points[i][k]) * (x - i as f32)
        })
    }
}
impl Lut {
    /// Between the points of the cube, in the pyramid the colour lies in. Greys stay on the line of greys that way.
    pub fn at(&self, c: [f32; 3]) -> [f32; 3] {
        let n = self.size as usize;
        let x = c.map(|v| v.clamp(0.0, 1.0) * (n - 1) as f32);
        let i = x.map(|v| (v as usize).min(n - 2));
        let f: [f32; 3] = std::array::from_fn(|k| x[k] - i[k] as f32);
        let mut order = [0, 1, 2];
        order.sort_by(|a, b| f[*b].total_cmp(&f[*a]));
        let step = [1, n, n * n];
        let mut at = i[0] + i[1] * n + i[2] * n * n;
        let mut out = self.to[at].map(|v| v * (1.0 - f[order[0]]));
        for (j, k) in order.into_iter().enumerate() {
            at += step[k];
            let share = f[k] - order.get(j + 1).map_or(0.0, |k| f[*k]);
            for (o, v) in out.iter_mut().zip(self.to[at]) { *o += v * share; }
        }
        out
    }
}

pub fn open(p: &Path) -> Result<Lut, String> {
    let b = std::fs::read(p).map_err(|_| "This LUT can't be opened. Check that the disk it's on is connected.".to_string())?;
    read(&String::from_utf8_lossy(&b))
}
pub fn read(text: &str) -> Result<Lut, String> {
    let bad = || "This LUT can't be read. It may be damaged or cut short.".to_string();
    let (mut one, mut three) = (0usize, 0usize);
    let (mut low, mut high, mut low1, mut high1) = ([0.0f32; 3], [1.0f32; 3], None, None);
    let mut rows: Vec<[f32; 3]> = vec![];
    for line in text.trim_start_matches('\u{feff}').split(['\n', '\r']) {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') { continue; }
        let mut w = line.split_whitespace();
        let first = w.next().unwrap();
        if let Ok(r) = first.parse::<f32>() {
            let mut next = || w.next().and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite()).ok_or_else(bad);
            let row = [r, next()?, next()?];
            if !r.is_finite() || rows.len() > 129 * 129 * 129 + 65536 { return Err(bad()); }
            rows.push(row);
            continue;
        }
        let v: Vec<f32> = w.filter_map(|v| v.parse().ok()).collect();
        let three_of = |v: &[f32]| -> Result<[f32; 3], String> { v.get(..3).and_then(|v| v.try_into().ok()).ok_or_else(bad) };
        let two_of = |v: &[f32]| if let [a, b, ..] = v { Ok(([*a; 3], [*b; 3])) } else { Err(bad()) };
        match first.to_ascii_uppercase().as_str() {
            "LUT_1D_SIZE" => one = *v.first().ok_or_else(bad)? as usize,
            "LUT_3D_SIZE" => three = *v.first().ok_or_else(bad)? as usize,
            "DOMAIN_MIN" => low = three_of(&v)?,
            "DOMAIN_MAX" => high = three_of(&v)?,
            "LUT_3D_INPUT_RANGE" => (low, high) = two_of(&v)?,
            "LUT_1D_INPUT_RANGE" => { let (a, b) = two_of(&v)?; (low1, high1) = (Some(a), Some(b)); }
            _ => {} // a title, or something only other programs need
        }
    }
    if (one, three) == (0, 0) { return Err("This file isn't a LUT this app can read. It has no size in it.".into()); }
    if (one != 0 && !(2..=65536).contains(&one)) || (three != 0 && !(2..=129).contains(&three)) { return Err("This LUT is a size this app can't use.".into()); }
    if rows.len() != one + three.pow(3) { return Err(bad()); }
    if (0..3).any(|k| !(high[k] > low[k])) { return Err(bad()); }
    let rest = rows.split_off(one);
    let curve = (one > 0).then(|| Curve { points: rows, low: low1.unwrap_or(if three == 0 { low } else { [0.0; 3] }), high: high1.unwrap_or(if three == 0 { high } else { [1.0; 3] }) });
    let cube = (three > 0).then_some(Lut { size: three as u32, to: rest });
    if curve.as_ref().is_some_and(|c| (0..3).any(|k| !(c.high[k] > c.low[k]))) { return Err(bad()); }
    // Most are a plain cube. Curves, and cubes for another range, are turned into one.
    if curve.is_none() && low == [0.0; 3] && high == [1.0; 3] { return Ok(cube.unwrap()); }
    let n = 65usize;
    let to = (0..n * n * n).map(|i| {
        let mut c = [i % n, i / n % n, i / n / n].map(|v| v as f32 / (n - 1) as f32);
        if let Some(k) = &curve { c = k.at(c); }
        if let Some(l) = &cube { c = l.at(std::array::from_fn(|k| (c[k] - low[k]) / (high[k] - low[k]))); }
        c
    }).collect();
    Ok(Lut { size: n as u32, to })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cube(n: usize, head: &str, f: impl Fn([f32; 3]) -> [f32; 3]) -> String {
        let mut s = format!("TITLE \"Test look\"\n# a remark\nLUT_3D_SIZE {n}\n{head}\n");
        for i in 0..n * n * n { let c = f([i % n, i / n % n, i / n / n].map(|v| v as f32 / (n - 1) as f32)); s += &format!("{} {} {}\r\n", c[0], c[1], c[2]); }
        s
    }
    fn near(a: [f32; 3], b: [f32; 3]) { for k in 0..3 { assert!((a[k] - b[k]).abs() < 2e-3, "{a:?} {b:?}"); } }
    #[test]
    fn colours_come_out_as_the_file_says() {
        let l = read(&cube(17, "", |c| [c[2], c[0] * 0.5, 1.0 - c[1]])).unwrap();
        for c in [[0.0, 0.0, 0.0], [1.0, 1.0, 1.0], [0.2, 0.7, 0.4], [0.99, 0.01, 0.5]] { near(l.at(c), [c[2], c[0] * 0.5, 1.0 - c[1]]); }
        near(l.at([-1.0, 2.0, 0.5]), [0.5, 0.0, 0.0]);
    }
    #[test]
    fn curves_and_other_ranges() {
        let half = read("LUT_1D_SIZE 3\n0 0 0\n0.25 0.25 0.25\n0.5 0.5 0.5\n").unwrap();
        near(half.at([0.3, 0.6, 1.0]), [0.15, 0.3, 0.5]);
        // a cube for 0 to 2: 1 is its middle
        let wide = read(&cube(5, "DOMAIN_MIN 0 0 0\nDOMAIN_MAX 2 2 2", |c| c)).unwrap();
        near(wide.at([1.0, 0.5, 0.0]), [0.5, 0.25, 0.0]);
        let both = read(&cube(5, "", |c| c.map(|v| 1.0 - v)).replacen("LUT_3D", "LUT_1D_SIZE 2\nLUT_3D", 1).replacen("\n0", "\n0", 1).replace("LUT_3D_SIZE 5\n\n", "LUT_3D_SIZE 5\n0 0 0\n0.5 0.5 0.5\n")).unwrap();
        near(both.at([1.0, 0.5, 0.0]), [0.5, 0.75, 1.0]);
    }
    #[test]
    fn broken_ones_are_refused() {
        let good = cube(4, "", |c| c);
        assert!(read(&good[..good.len() / 2]).is_err());
        for t in ["", "hello", "LUT_3D_SIZE 999\n0 0 0", "LUT_3D_SIZE 1\n0 0 0", "LUT_3D_SIZE 2\n0 0 nan", "LUT_3D_SIZE\n", "LUT_3D_SIZE 2\nDOMAIN_MAX 0 0 0\n"] { assert!(read(t).is_err(), "{t}"); }
    }
}
