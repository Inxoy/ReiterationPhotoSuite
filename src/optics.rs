//! Camera bodies, lenses and the geometry of a single light path through them.
//!
//! Lengths on the film side are millimetres, lengths in the world are metres.
//! View space is x right, y up, z forward.

use glam::{Mat4, Vec2, Vec3, Vec4};
use serde::{Deserialize, Serialize};

pub const NEAR: f32 = 0.02;
/// The scene is rendered slightly wider than the frame, so distortion and
/// aberrations have something to pull in from outside the edge.
pub const OVERSCAN: f32 = 1.12;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shutter {
    /// In the lens: the whole frame is exposed at once.
    Leaf,
    /// Two curtains crossing the frame. `vertical` is along the short side.
    FocalPlane { travel_ms: f32, vertical: bool },
}

pub struct Body {
    pub name: &'static str,
    /// Landscape film gate, mm.
    pub gate: [f32; 2],
    pub shutter: Shutter,
    /// Fastest marked speed, seconds.
    pub fastest: f32,
    /// Has tilt, swing, rise and shift.
    pub movements: bool,
}

pub const BODIES: &[Body] = &[
    Body { name: "35mm SLR", gate: [36.0, 24.0], shutter: Shutter::FocalPlane { travel_ms: 7.0, vertical: true }, fastest: 1.0 / 2000.0, movements: false },
    Body { name: "35mm rangefinder (cloth curtain)", gate: [36.0, 24.0], shutter: Shutter::FocalPlane { travel_ms: 18.0, vertical: false }, fastest: 1.0 / 1000.0, movements: false },
    Body { name: "Half frame compact", gate: [24.0, 18.0], shutter: Shutter::Leaf, fastest: 1.0 / 500.0, movements: false },
    Body { name: "Monochrome digital APS-C", gate: [23.6, 15.7], shutter: Shutter::FocalPlane { travel_ms: 4.0, vertical: true }, fastest: 1.0 / 8000.0, movements: false },
    Body { name: "6x6 twin lens reflex", gate: [56.0, 56.0], shutter: Shutter::Leaf, fastest: 1.0 / 500.0, movements: false },
    Body { name: "6x6 plastic toy camera", gate: [56.0, 56.0], shutter: Shutter::Leaf, fastest: 1.0 / 100.0, movements: false },
    Body { name: "6x7 SLR", gate: [69.0, 56.0], shutter: Shutter::FocalPlane { travel_ms: 25.0, vertical: false }, fastest: 1.0 / 1000.0, movements: false },
    Body { name: "6x17 panoramic", gate: [168.0, 56.0], shutter: Shutter::Leaf, fastest: 1.0 / 500.0, movements: true },
    Body { name: "Press camera 4x5 (slit curtain)", gate: [120.0, 95.0], shutter: Shutter::FocalPlane { travel_ms: 55.0, vertical: true }, fastest: 1.0 / 1000.0, movements: false },
    Body { name: "4x5 view camera", gate: [120.0, 95.0], shutter: Shutter::Leaf, fastest: 1.0 / 400.0, movements: true },
    Body { name: "8x10 view camera", gate: [245.0, 194.0], shutter: Shutter::Leaf, fastest: 1.0 / 60.0, movements: true },
];

/// Aberrations are transverse ray errors in mm on film, for a ray through the
/// rim of the fully open aperture landing at the edge of the image circle.
/// Because they are applied per ray, stopping down cleans them up by itself.
pub struct Lens {
    pub name: &'static str,
    /// Shortest and longest focal length. Equal for a prime.
    pub focal: [f32; 2],
    pub max_n: f32,
    pub min_n: f32,
    /// Zero is a perfectly round diaphragm.
    pub blades: u32,
    /// 0 straight blades, 1 fully rounded.
    pub roundness: f32,
    pub close_focus: f32,
    /// Diameter of the illuminated circle, mm.
    pub circle: f32,
    pub spherical: f32,
    pub coma: f32,
    pub astigmatism: f32,
    pub field_curve: f32,
    pub distortion: f32,
    /// Relative magnification error between red and blue.
    pub chroma: f32,
    /// How far the barrel cuts into the pupil at the edge (cat's-eye bokeh).
    pub barrel: f32,
    /// Fraction of light scattered into a wide veil.
    pub veil: f32,
    pub pinhole: bool,
}

const PLAIN: Lens = Lens {
    name: "", focal: [50.0, 50.0], max_n: 2.0, min_n: 16.0, blades: 6, roundness: 0.2, close_focus: 0.5, circle: 43.3,
    spherical: 0.01, coma: 0.015, astigmatism: 0.02, field_curve: 0.02, distortion: 0.0, chroma: 0.0003, barrel: 0.45,
    veil: 0.01, pinhole: false,
};

pub const LENSES: &[Lens] = &[
    // 35mm
    Lens { name: "21mm f/3.5 wide", focal: [21.0, 21.0], max_n: 3.5, min_n: 22.0, distortion: 0.035, barrel: 0.7, chroma: 0.0008, close_focus: 0.3, ..PLAIN },
    Lens { name: "28mm f/2.8 street", focal: [28.0, 28.0], max_n: 2.8, min_n: 22.0, distortion: 0.02, barrel: 0.6, close_focus: 0.3, ..PLAIN },
    Lens { name: "35mm f/2 reportage", focal: [35.0, 35.0], max_n: 2.0, blades: 8, distortion: 0.01, barrel: 0.55, close_focus: 0.3, ..PLAIN },
    Lens { name: "50mm f/1.4 standard", max_n: 1.4, spherical: 0.05, coma: 0.05, astigmatism: 0.04, distortion: 0.008, barrel: 0.6, ..PLAIN },
    Lens { name: "50mm f/0.95 night", max_n: 0.95, blades: 10, roundness: 0.6, spherical: 0.14, coma: 0.12, astigmatism: 0.06, field_curve: 0.08, barrel: 0.8, veil: 0.05, close_focus: 1.0, ..PLAIN },
    Lens { name: "58mm f/2 swirl", focal: [58.0, 58.0], max_n: 2.0, blades: 13, roundness: 1.0, spherical: 0.06, coma: 0.08, astigmatism: 0.4, field_curve: 0.25, barrel: 1.05, veil: 0.03, ..PLAIN },
    Lens { name: "85mm f/1.4 portrait", focal: [85.0, 85.0], max_n: 1.4, blades: 9, roundness: 0.7, spherical: 0.05, distortion: -0.004, barrel: 0.55, close_focus: 0.85, ..PLAIN },
    Lens { name: "135mm f/2.8 tele", focal: [135.0, 135.0], max_n: 2.8, min_n: 22.0, blades: 8, distortion: -0.006, barrel: 0.35, close_focus: 1.5, ..PLAIN },
    Lens { name: "35-70mm f/3.5 zoom", focal: [35.0, 70.0], max_n: 3.5, min_n: 22.0, spherical: 0.04, distortion: 0.025, chroma: 0.001, barrel: 0.7, veil: 0.03, ..PLAIN },
    Lens { name: "80-200mm f/4 zoom", focal: [80.0, 200.0], max_n: 4.0, min_n: 32.0, spherical: 0.03, distortion: -0.015, chroma: 0.001, barrel: 0.5, veil: 0.03, close_focus: 1.5, ..PLAIN },
    // Medium format
    Lens { name: "60mm f/8 plastic meniscus", focal: [60.0, 60.0], max_n: 8.0, min_n: 13.0, blades: 0, circle: 78.0, spherical: 0.12, coma: 0.35, astigmatism: 0.5, field_curve: 0.7, distortion: 0.05, chroma: 0.004, barrel: 1.0, veil: 0.06, close_focus: 1.0, ..PLAIN },
    Lens { name: "75mm f/3.5 four-element", focal: [75.0, 75.0], max_n: 3.5, min_n: 22.0, blades: 5, roundness: 0.0, circle: 90.0, spherical: 0.05, astigmatism: 0.1, field_curve: 0.08, barrel: 0.6, close_focus: 1.0, ..PLAIN },
    Lens { name: "105mm f/2.4 medium format", focal: [105.0, 105.0], max_n: 2.4, min_n: 22.0, blades: 9, roundness: 0.4, circle: 95.0, spherical: 0.07, coma: 0.05, barrel: 0.65, close_focus: 1.0, ..PLAIN },
    // Large format
    Lens { name: "90mm f/8 large format wide", focal: [90.0, 90.0], max_n: 8.0, min_n: 64.0, circle: 216.0, barrel: 0.4, close_focus: 0.3, ..PLAIN },
    Lens { name: "150mm f/5.6 large format", focal: [150.0, 150.0], max_n: 5.6, min_n: 64.0, circle: 210.0, barrel: 0.5, close_focus: 0.3, ..PLAIN },
    Lens { name: "210mm f/3.6 Petzval portrait", focal: [210.0, 210.0], max_n: 3.6, min_n: 32.0, blades: 0, circle: 165.0, spherical: 0.12, coma: 0.2, astigmatism: 1.4, field_curve: 2.2, barrel: 1.0, veil: 0.05, close_focus: 1.0, ..PLAIN },
    Lens { name: "250mm f/5.6 soft focus", focal: [250.0, 250.0], max_n: 5.6, min_n: 45.0, blades: 0, circle: 320.0, spherical: 1.1, coma: 0.15, barrel: 0.5, veil: 0.12, close_focus: 1.0, ..PLAIN },
    Lens { name: "300mm f/9 process", focal: [300.0, 300.0], max_n: 9.0, min_n: 128.0, circle: 380.0, barrel: 0.3, close_focus: 0.5, ..PLAIN },
    // No glass
    Lens { name: "Pinhole 50mm f/167", focal: [50.0, 50.0], max_n: 167.0, min_n: 167.0, blades: 0, circle: 170.0, spherical: 0.0, coma: 0.0, astigmatism: 0.0, field_curve: 0.0, chroma: 0.0, barrel: 0.0, veil: 0.02, close_focus: 0.05, pinhole: true, ..PLAIN },
    Lens { name: "Pinhole 150mm f/290", focal: [150.0, 150.0], max_n: 290.0, min_n: 290.0, blades: 0, circle: 420.0, spherical: 0.0, coma: 0.0, astigmatism: 0.0, field_curve: 0.0, chroma: 0.0, barrel: 0.0, veil: 0.02, close_focus: 0.05, pinhole: true, ..PLAIN },
];

/// Ways to break the physics. Only consulted while `enabled`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Breaks {
    pub enabled: bool,
    /// Shutter, aperture and ISO stop changing brightness.
    pub lock_exposure: bool,
    pub ignore_reciprocity: bool,
    /// Apertures and focal lengths the lens cannot reach.
    pub free_lens: bool,
    pub aberration: f32,
    pub depth_blur: f32,
    /// Seconds for the slit to cross the frame. Zero uses the body's shutter.
    pub slit_scan: f32,
}

impl Default for Breaks {
    fn default() -> Self {
        Self { enabled: false, lock_exposure: false, ignore_reciprocity: false, free_lens: false, aberration: 1.0, depth_blur: 1.0, slit_scan: 0.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pose {
    pub position: Vec3,
    /// Radians. Zero yaw looks along -Z.
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
}

impl Pose {
    /// Right, up, forward.
    pub fn axes(&self) -> [Vec3; 3] {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let forward = Vec3::new(sy * cp, sp, -cy * cp);
        let right = Vec3::new(cy, 0.0, sy);
        let up = right.cross(forward);
        let (sr, cr) = self.roll.sin_cos();
        [right * cr + up * sr, up * cr - right * sr, forward]
    }

    pub fn view(&self) -> Mat4 {
        let [r, u, f] = self.axes();
        let e = self.position;
        Mat4::from_cols(r.extend(-r.dot(e)), u.extend(-u.dot(e)), f.extend(-f.dot(e)), Vec4::W).transpose()
    }

    pub fn look_at(position: Vec3, target: Vec3) -> Self {
        let d = (target - position).normalize_or(Vec3::NEG_Z);
        Self { position, yaw: d.x.atan2(-d.z), pitch: d.y.clamp(-1.0, 1.0).asin(), roll: 0.0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Camera {
    pub body: usize,
    pub lens: usize,
    pub portrait: bool,
    pub focal: f32,
    pub f_number: f32,
    /// Seconds.
    pub shutter: f32,
    pub nd_stops: f32,
    /// Metres.
    pub focus: f32,
    pub pose: Pose,
    /// Degrees.
    pub tilt: f32,
    pub swing: f32,
    /// Rise and cross shift, mm.
    pub shift: Vec2,
    pub breaks: Breaks,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            body: 0, lens: 3, portrait: false, focal: 50.0, f_number: 8.0, shutter: 1.0, nd_stops: 0.0, focus: 5.0,
            pose: Pose::look_at(Vec3::new(0.0, 1.35, 5.0), Vec3::new(0.0, 1.0, 0.0)),
            tilt: 0.0, swing: 0.0, shift: Vec2::ZERO, breaks: Breaks::default(),
        }
    }
}

impl Camera {
    pub fn body(&self) -> &'static Body {
        &BODIES[self.body.min(BODIES.len() - 1)]
    }

    pub fn lens(&self) -> &'static Lens {
        &LENSES[self.lens.min(LENSES.len() - 1)]
    }

    pub fn breaks(&self) -> Breaks {
        if self.breaks.enabled { self.breaks } else { Breaks::default() }
    }

    pub fn gate(&self) -> Vec2 {
        let [w, h] = self.body().gate;
        if self.portrait { Vec2::new(h, w) } else { Vec2::new(w, h) }
    }

    /// Bring every setting inside what the equipment can do.
    pub fn constrain(&mut self) {
        let (lens, body, breaks) = (self.lens(), self.body(), self.breaks());
        if breaks.free_lens {
            self.focal = self.focal.clamp(4.0, 1200.0);
            self.f_number = self.f_number.clamp(0.2, 512.0);
        } else {
            self.focal = self.focal.clamp(lens.focal[0], lens.focal[1]);
            self.f_number = self.f_number.clamp(lens.max_n, lens.min_n);
        }
        self.shutter = self.shutter.clamp(body.fastest, 3600.0);
        self.focus = self.focus.clamp(if breaks.free_lens { self.focal * 0.0021 } else { lens.close_focus }, 10_000.0);
        if !body.movements && !breaks.free_lens {
            self.tilt = 0.0;
            self.swing = 0.0;
            self.shift = Vec2::ZERO;
        }
    }

    /// Lens to film distance, mm. Grows as focus gets closer, which gives
    /// focus breathing and bellows extension for free.
    pub fn image_distance(&self, focal: f32, focus: f32) -> f32 {
        if self.lens().pinhole {
            return focal;
        }
        let u = (focus * 1000.0).max(focal * 1.05);
        focal * u / (u - focal)
    }

    /// The f-number the film actually sees.
    pub fn effective_n(&self) -> f32 {
        self.f_number * self.image_distance(self.focal, self.focus) / self.focal
    }

    /// Curtain travel in seconds, and whether it runs across image x.
    pub fn curtain(&self) -> (f32, bool) {
        let slit = self.breaks().slit_scan;
        match self.body().shutter {
            Shutter::FocalPlane { travel_ms, vertical } => {
                (if slit > 0.0 { slit } else { travel_ms * 0.001 }, vertical == self.portrait)
            }
            Shutter::Leaf => (slit, !self.portrait),
        }
    }

    /// From the first row opening to the last row closing.
    pub fn window(&self) -> f32 {
        self.shutter + self.curtain().0
    }

    /// World to clip space for light passing through one point of the pupil.
    ///
    /// A point at view position p lands on film at
    ///   v * (p.xy/p.z + l * (1/focus(p) - 1/p.z))
    /// for a pupil offset l. With a tilted lens 1/focus is linear in the image
    /// position (Scheimpflug), so the whole thing is still a single matrix.
    pub fn view_projection(&self, pose: &Pose, focal: f32, focus: f32, pupil_m: Vec2, jitter_mm: Vec2, overscan: f32) -> Mat4 {
        let v = self.image_distance(focal, focus);
        let half = self.gate() * 0.5 * overscan;
        let focal_m = focal * 0.001;
        let k = Vec3::new(
            -self.swing.to_radians().sin() / focal_m,
            -self.tilt.to_radians().sin() / focal_m,
            // Without glass nothing converges: every point spreads to the size
            // of the hole, as if focused behind the camera.
            if self.lens().pinhole { -1000.0 / v } else { 1.0 / focus },
        );
        let offset = jitter_mm - self.shift;
        let row = |axis: usize| {
            let l = pupil_m[axis];
            let mut r = (k * l * v).extend(-l * v);
            r[axis] += v;
            r.z += offset[axis];
            r / half[axis]
        };
        // Reversed, infinite depth.
        let projection = Mat4::from_cols(row(0), row(1), Vec4::new(0.0, 0.0, 0.0, NEAR), Vec4::Z).transpose();
        projection * pose.view()
    }

    /// Hyperfocal-style depth of field limits in metres, for the readout.
    pub fn depth_of_field(&self) -> (f32, f32) {
        let coc = self.gate().length() / 1500.0;
        let h = self.focal * self.focal / (self.f_number * coc) + self.focal;
        let u = self.focus * 1000.0;
        let near = u * (h - self.focal) / (h + u - 2.0 * self.focal);
        let far = if u >= h { f32::INFINITY } else { u * (h - self.focal) / (h - u) };
        (near * 0.001, far * 0.001)
    }
}

/// Uniform point in the aperture, inside the unit circle.
pub fn sample_pupil(u: f32, v: f32, blades: u32, roundness: f32) -> Vec2 {
    use std::f32::consts::{PI, TAU};
    if blades < 3 {
        return Vec2::from_angle(u * TAU) * v.sqrt();
    }
    // Pick one triangle of the polygon, then a uniform point in it.
    let n = blades as f32;
    let scaled = u.clamp(0.0, 0.999_999) * n;
    let (side, along) = (scaled.floor(), scaled.fract());
    let a = Vec2::from_angle(side / n * TAU);
    let b = Vec2::from_angle((side + 1.0) / n * TAU);
    let p = a.lerp(b, along) * v.sqrt();
    let angle = p.y.atan2(p.x).rem_euclid(TAU / n) - PI / n;
    let edge = (PI / n).cos() / angle.cos();
    p * (1.0 + (1.0 / edge - 1.0) * roundness)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film_position(m: Mat4, p: Vec3) -> Vec2 {
        let c = m * p.extend(1.0);
        Vec2::new(c.x, c.y) / c.w
    }

    #[test]
    fn plane_of_focus_is_sharp_and_the_rest_is_not() {
        let mut cam = Camera { f_number: 1.4, ..Default::default() };
        cam.pose = Pose { position: Vec3::ZERO, yaw: 0.0, pitch: 0.0, roll: 0.0 };
        let at = |l: Vec2, p: Vec3| film_position(cam.view_projection(&cam.pose, 50.0, 5.0, l, Vec2::ZERO, 1.0), p);
        let edge = Vec2::new(0.0178, 0.0);
        let sharp = Vec3::new(0.7, 0.3, -5.0);
        assert!(at(Vec2::ZERO, sharp).distance(at(edge, sharp)) < 1e-5);
        let soft = Vec3::new(0.7, 0.3, -20.0);
        assert!(at(Vec2::ZERO, soft).distance(at(edge, soft)) > 1e-3);
    }

    #[test]
    fn pinhole_blur_is_as_wide_as_the_hole() {
        let lens = LENSES.iter().position(|l| l.pinhole).unwrap();
        let cam = Camera { lens, pose: Pose { position: Vec3::ZERO, yaw: 0.0, pitch: 0.0, roll: 0.0 }, ..Default::default() };
        let far = Vec3::new(0.0, 0.0, -1000.0);
        let at = |l: Vec2| film_position(cam.view_projection(&cam.pose, 50.0, 5.0, l, Vec2::ZERO, 1.0), far);
        let mm = at(Vec2::ZERO).distance(at(Vec2::new(0.0003, 0.0))) * cam.gate().x * 0.5;
        assert!((mm - 0.3).abs() < 0.01);
    }

    #[test]
    fn right_is_right_and_up_is_up() {
        let cam = Camera { pose: Pose { position: Vec3::ZERO, yaw: 0.0, pitch: 0.0, roll: 0.0 }, ..Default::default() };
        let p = film_position(cam.view_projection(&cam.pose, 50.0, 5.0, Vec2::ZERO, Vec2::ZERO, 1.0), Vec3::new(1.0, 1.0, -10.0));
        assert!(p.x > 0.0 && p.y > 0.0);
    }

    #[test]
    fn pupil_stays_inside_the_unit_circle() {
        for i in 0..1000 {
            let (u, v) = (i as f32 / 1000.0, (i as f32 * 0.618).fract());
            assert!(sample_pupil(u, v, 5, 0.0).length() <= 1.0001);
            assert!(sample_pupil(u, v, 7, 1.0).length() <= 1.0001);
        }
    }
}
