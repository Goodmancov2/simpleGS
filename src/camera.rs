//! Going round, closer and along.
use crate::order::Look;
use glam::{Quat, Vec3};
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq)]
pub struct Camera { pub middle: Vec3, /// radians
    pub turn: f32, pub tilt: f32, pub away: f32, /// lens, as on a full-frame camera
    pub mm: f32, /// which way is up in the file: +y -y +z -z +x -x
    pub up: u8 }

const UPS: [Vec3; 6] = [Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z, Vec3::X, Vec3::NEG_X];

/// Half the height of the picture on a 36 x 24 mm sensor, for a window of this shape.
fn half_frame(shape: f32) -> f32 { if shape >= 1.5 { 18.0 / shape } else if shape >= 1.0 { 12.0 } else if shape > 2.0 / 3.0 { 12.0 / shape } else { 18.0 } }

impl Camera {
    fn stand(&self) -> Quat { Quat::from_rotation_arc(Vec3::Y, UPS[self.up as usize % 6]) }
    pub fn eye(&self) -> Vec3 { self.middle + self.stand() * (Vec3::new(self.tilt.cos() * self.turn.cos(), self.tilt.sin(), self.tilt.cos() * self.turn.sin()) * self.away) }
    pub fn lens(&self, w: f32, h: f32) -> f32 { self.mm / half_frame(w / h) * h * 0.5 }
    pub fn look(&self, w: f32, h: f32) -> Look {
        let eye = self.eye();
        let ahead = (self.middle - eye).normalize();
        let right = ahead.cross(self.stand() * Vec3::Y).normalize();
        let f = self.lens(w, h);
        Look { eye, right, up: right.cross(ahead), ahead, half: [w * 0.5 / f * 1.12 + 0.02, h * 0.5 / f * 1.12 + 0.02], least: 0.0 }
    }
    /// Slide the point being looked at: right, up (both along the picture) and forward along the ground, in metres.
    pub fn slide(&mut self, right: f32, up: f32, forward: f32, w: f32, h: f32) {
        let l = self.look(w, h);
        let sky = self.stand() * Vec3::Y;
        self.middle += l.right * right + l.up * up + sky.cross(l.right).normalize() * forward;
    }
    /// Part of the way from here to there, for smooth movement. Snaps when close.
    pub fn towards(&self, to: &Camera, t: f32) -> Camera {
        let c = Camera { middle: self.middle.lerp(to.middle, t), turn: self.turn + (to.turn - self.turn) * t, tilt: self.tilt + (to.tilt - self.tilt) * t, away: self.away * (to.away / self.away).powf(t), mm: self.mm * (to.mm / self.mm).powf(t), up: to.up };
        let near = c.middle.distance(to.middle) < 2e-4 * to.away && (c.turn - to.turn).abs() < 2e-4 && (c.tilt - to.tilt).abs() < 2e-4 && (c.away / to.away - 1.0).abs() < 3e-4 && (c.mm / to.mm - 1.0).abs() < 3e-4;
        if near { *to } else { c }
    }
    pub fn save(&self, light: f32) -> Value { json!({"middle": self.middle.to_array(), "azimuth": self.turn.to_degrees(), "elevation": self.tilt.to_degrees(), "distance": self.away, "lens": self.mm, "up": self.up, "light": light}) }
    pub fn read(v: &Value) -> Option<(Camera, Option<f32>)> {
        let n = |k: &str| v[k].as_f64().map(|x| x as f32);
        let m = v["middle"].as_array()?;
        let middle = Vec3::from(std::array::from_fn(|k| m.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32));
        Some((Camera { middle, turn: n("azimuth")?.to_radians(), tilt: n("elevation")?.to_radians(), away: n("distance")?.max(1e-3), mm: n("lens").unwrap_or(50.0).clamp(12.0, 300.0), up: n("up").unwrap_or(0.0) as u8 % 6 }, n("light")))
    }
    /// A fair first view of a file that does not say where to stand.
    pub fn guess(at: &[[f32; 4]]) -> Camera {
        let step = (at.len() / 50_000).max(1);
        let mid = |f: &dyn Fn(&[f32; 4]) -> f32| { let mut v: Vec<f32> = at.iter().step_by(step).map(f).collect(); v.sort_by(f32::total_cmp); v.get(v.len() / 2).copied().unwrap_or(0.0) };
        let middle = Vec3::new(mid(&|p| p[0]), mid(&|p| p[1]), mid(&|p| p[2]));
        let mut far: Vec<f32> = at.iter().step_by(step).map(|p| Vec3::new(p[0], p[1], p[2]).distance(middle)).collect();
        far.sort_by(f32::total_cmp);
        let part = |k: usize| far.get(far.len() * k / 100).copied().unwrap_or(1.0).max(1e-3);
        // A single thing has an edge: stand back until it fits. A whole place goes on and on: stand inside it.
        let away = if part(98) < 2.6 * part(50) { part(98) * 3.4 } else { part(50) * 2.6 };
        Camera { middle, turn: -0.4, tilt: 0.24, away, mm: 50.0, up: 0 }
    }
}
