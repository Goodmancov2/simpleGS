//! Which splats are in view, nearest first. A counting sort across all processor cores.
use glam::Vec3;
use rayon::prelude::*;

#[derive(Clone, Copy, PartialEq)]
pub struct Look { pub eye: Vec3, pub right: Vec3, pub up: Vec3, pub ahead: Vec3, /// half width and height of the picture at 1 m, with a margin
    pub half: [f32; 2], /// splats whose reach is smaller than this share of their distance are left out
    pub least: f32 }

pub const NEAR: f32 = 0.02;
const SHIFT: u32 = 10;
const LANES: usize = 24;

#[derive(Default)]
pub struct Sorter { keys: Vec<u32>, counts: Vec<u32> }
struct Slots(*mut u32);
unsafe impl Sync for Slots {}

impl Sorter {
    /// `at`: x, y, z, reach.
    pub fn sort(&mut self, at: &[[f32; 4]], l: &Look) -> Vec<u32> {
        let base = NEAR.to_bits() >> SHIFT;
        let buckets = ((2000f32.to_bits() >> SHIFT) - base + 1) as usize;
        let part = at.len().div_ceil(LANES).max(1);
        self.keys.resize(at.len(), 0);
        self.counts.clear();
        self.counts.resize(buckets * LANES, 0);
        let side = [(1.0 + l.half[0] * l.half[0]).sqrt(), (1.0 + l.half[1] * l.half[1]).sqrt()];
        self.keys.par_chunks_mut(part).zip(at.par_chunks(part)).zip(self.counts.par_chunks_mut(buckets)).for_each(|((keys, at), counts)| {
            for (key, p) in keys.iter_mut().zip(at) {
                let d = Vec3::new(p[0], p[1], p[2]) - l.eye;
                let (z, r) = (d.dot(l.ahead), p[3]);
                let seen = z > NEAR && r > l.least * z && d.dot(l.right).abs() - r * side[0] < z * l.half[0] && d.dot(l.up).abs() - r * side[1] < z * l.half[1];
                *key = if seen { let k = ((z.to_bits() >> SHIFT) - base).min(buckets as u32 - 1); counts[k as usize] += 1; k } else { u32::MAX };
            }
        });
        let mut sum = 0;
        for b in 0..buckets { for lane in 0..LANES { let c = &mut self.counts[lane * buckets + b]; let n = *c; *c = sum; sum += n; } }
        let mut out: Vec<u32> = Vec::with_capacity(sum as usize);
        let slots = Slots(out.as_mut_ptr());
        let slots = &slots;
        self.keys.par_chunks(part).zip(self.counts.par_chunks_mut(buckets)).enumerate().for_each(|(lane, (keys, counts))| {
            for (i, &k) in keys.iter().enumerate() {
                // Safe: the counts give every splat in view its own place below `sum`.
                if k != u32::MAX { let c = &mut counts[k as usize]; unsafe { slots.0.add(*c as usize).write((lane * part + i) as u32) }; *c += 1; }
            }
        });
        unsafe { out.set_len(sum as usize) };
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nearest_first_and_nothing_lost() {
        let at: Vec<[f32; 4]> = (0..50_000u32).map(|i| { let r = |k: u32| (i.wrapping_mul(2_654_435_761).rotate_left(k) % 10_000) as f32 / 1000.0 - 5.0; [r(3), r(11), r(19), 0.01] }).collect();
        let l = Look { eye: Vec3::new(0.0, 0.0, -7.0), right: Vec3::X, up: Vec3::Y, ahead: Vec3::Z, half: [0.5, 0.3], least: 0.0 };
        let v = Sorter::default().sort(&at, &l);
        let z: Vec<f32> = v.iter().map(|&i| at[i as usize][2] + 7.0).collect();
        assert!(z.windows(2).all(|w| w[0] <= w[1] * 1.0003));
        let want = at.iter().filter(|p| { let z = p[2] + 7.0; z > NEAR && p[0].abs() < z * 0.5 && p[1].abs() < z * 0.3 }).count();
        assert!(v.len() >= want && v.len() < want + want / 20);
        let mut u = v.clone(); u.sort(); u.dedup(); assert_eq!(u.len(), v.len());
    }
}
