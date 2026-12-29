//! Film in black and white and in colour, filters and paper. Everything here acts after the
//! exposure, so it can be changed without exposing again.

use crate::optics::Camera;
use crate::render::DevelopUniform;
use serde::{Deserialize, Serialize};

/// Stocks are approximations modelled on published behaviour, not measurements.
pub struct Film {
    pub name: &'static str,
    pub iso: f32,
    pub gamma: f32,
    /// Density range above base.
    pub range: f32,
    /// Diffuse RMS granularity x1000 (48 micron aperture, density 1).
    pub rms: f32,
    /// Size of a grain clump, microns.
    pub grain_um: f32,
    /// Response to linear red, green, blue. Sums to 1 in black and white; in
    /// colour it is the balance of the three layers.
    pub spectral: [f32; 3],
    /// Purity of the colours. Zero is black and white film.
    pub saturation: f32,
    /// Reciprocity: metered time t acts like t^(1/p) beyond one second.
    pub reciprocity: f32,
    pub halation: f32,
}

pub const FILMS: &[Film] = &[
    Film { name: "Cubic 400 (HP5 type)", iso: 400.0, gamma: 0.62, range: 2.2, rms: 16.0, grain_um: 11.0, spectral: [0.30, 0.42, 0.28], saturation: 0.0, reciprocity: 1.31, halation: 0.015 },
    Film { name: "Gritty 400 (Tri-X type)", iso: 400.0, gamma: 0.70, range: 2.3, rms: 17.0, grain_um: 13.0, spectral: [0.33, 0.39, 0.28], saturation: 0.0, reciprocity: 1.54, halation: 0.02 },
    Film { name: "Fast 3200 (Delta 3200 type)", iso: 3200.0, gamma: 0.66, range: 2.0, rms: 26.0, grain_um: 19.0, spectral: [0.34, 0.38, 0.28], saturation: 0.0, reciprocity: 1.33, halation: 0.03 },
    Film { name: "Classic 125 (FP4 type)", iso: 125.0, gamma: 0.62, range: 2.3, rms: 11.0, grain_um: 8.0, spectral: [0.28, 0.42, 0.30], saturation: 0.0, reciprocity: 1.26, halation: 0.012 },
    Film { name: "Tabular 100 (T-Max type)", iso: 100.0, gamma: 0.65, range: 2.5, rms: 8.0, grain_um: 5.0, spectral: [0.33, 0.40, 0.27], saturation: 0.0, reciprocity: 1.15, halation: 0.008 },
    Film { name: "Night 100 (Acros type)", iso: 100.0, gamma: 0.63, range: 2.4, rms: 7.0, grain_um: 5.0, spectral: [0.24, 0.46, 0.30], saturation: 0.0, reciprocity: 1.03, halation: 0.008 },
    Film { name: "Slow 50 (Pan F type)", iso: 50.0, gamma: 0.74, range: 2.5, rms: 7.0, grain_um: 5.0, spectral: [0.29, 0.42, 0.29], saturation: 0.0, reciprocity: 1.33, halation: 0.01 },
    Film { name: "Ortho 80 (blind to red)", iso: 80.0, gamma: 0.75, range: 2.3, rms: 9.0, grain_um: 7.0, spectral: [0.02, 0.50, 0.48], saturation: 0.0, reciprocity: 1.25, halation: 0.02 },
    Film { name: "Surveillance 200 (near infrared, no anti-halation)", iso: 200.0, gamma: 0.78, range: 2.3, rms: 15.0, grain_um: 12.0, spectral: [0.62, 0.28, 0.10], saturation: 0.0, reciprocity: 1.43, halation: 0.14 },
    Film { name: "Surveillance 1600 (pushed newsprint)", iso: 1600.0, gamma: 0.95, range: 2.1, rms: 32.0, grain_um: 24.0, spectral: [0.36, 0.38, 0.26], saturation: 0.0, reciprocity: 1.45, halation: 0.06 },
    Film { name: "Colour 160, natural (Portra type)", iso: 160.0, gamma: 0.60, range: 2.4, rms: 7.0, grain_um: 6.0, spectral: [1.02, 1.0, 0.97], saturation: 1.05, reciprocity: 1.25, halation: 0.012 },
    Film { name: "Colour 400, warm (Gold type)", iso: 400.0, gamma: 0.66, range: 2.3, rms: 12.0, grain_um: 9.0, spectral: [1.10, 1.0, 0.84], saturation: 1.2, reciprocity: 1.3, halation: 0.02 },
    Film { name: "Colour 50, vivid (Velvia type)", iso: 50.0, gamma: 0.80, range: 2.6, rms: 6.0, grain_um: 5.0, spectral: [1.0, 1.0, 1.03], saturation: 1.5, reciprocity: 1.35, halation: 0.008 },
    Film { name: "Colour 800, night (tungsten, no anti-halation)", iso: 800.0, gamma: 0.64, range: 2.3, rms: 15.0, grain_um: 11.0, spectral: [0.82, 1.0, 1.30], saturation: 1.15, reciprocity: 1.3, halation: 0.12 },
];

pub const FILTERS: &[(&str, [f32; 3])] = &[
    ("None", [1.0, 1.0, 1.0]),
    ("Yellow", [1.0, 0.9, 0.25]),
    ("Orange", [1.0, 0.5, 0.06]),
    ("Red", [1.0, 0.08, 0.02]),
    ("Green", [0.25, 1.0, 0.25]),
    ("Blue", [0.05, 0.3, 1.0]),
];

/// Name, shadow colour, highlight colour.
pub const TONES: &[(&str, [f32; 3], [f32; 3])] = &[
    ("Neutral", [1.0, 1.0, 1.0], [1.0, 1.0, 1.0]),
    ("Selenium", [1.06, 0.97, 1.04], [1.0, 0.995, 0.99]),
    ("Warm fibre", [1.08, 1.0, 0.90], [1.0, 0.975, 0.93]),
    ("Sepia", [1.20, 0.98, 0.74], [1.0, 0.94, 0.82]),
    ("Cold", [0.93, 1.0, 1.10], [0.98, 1.0, 1.0]),
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Develop {
    pub film: usize,
    /// Stops of push processing. Negative pulls.
    pub push: f32,
    pub filter: usize,
    pub filter_compensate: bool,
    pub grade: f32,
    /// Print brightness in stops. Positive is lighter.
    pub print: f32,
    pub grain: f32,
    pub grain_size: f32,
    pub halation: f32,
    /// Extra diffusion, as from a mist filter.
    pub glow: f32,
    pub edge_burn: f32,
    pub tone: usize,
    pub seed: u32,
}

impl Default for Develop {
    fn default() -> Self {
        Self { film: 0, push: 0.0, filter: 0, filter_compensate: true, grade: 2.0, print: 0.0, grain: 1.0, grain_size: 1.0, halation: 1.0, glow: 0.0, edge_burn: 0.0, tone: 0, seed: 1 }
    }
}

impl Develop {
    pub fn film(&self) -> &'static Film {
        &FILMS[self.film.min(FILMS.len() - 1)]
    }

    pub fn exposure_index(&self) -> f32 {
        self.film().iso * self.push.exp2()
    }

    /// Stops lost to reciprocity failure.
    pub fn reciprocity_loss(&self, seconds: f32) -> f32 {
        if seconds <= 1.0 { 0.0 } else { seconds.log2() * (1.0 - 1.0 / self.film().reciprocity) }
    }

    /// Stops over (+) or under (-) a correct exposure for the given scene.
    pub fn exposure_error(&self, cam: &Camera, scene_ev: f32) -> f32 {
        let breaks = cam.breaks();
        if breaks.lock_exposure {
            return 0.0;
        }
        let n = cam.effective_n();
        let camera_ev = (n * n / cam.shutter).log2() - (self.exposure_index() / 100.0).log2();
        let reciprocity = if breaks.ignore_reciprocity { 0.0 } else { self.reciprocity_loss(cam.shutter) };
        scene_ev - camera_ev - cam.nd_stops - reciprocity
    }

    pub fn uniform(&self, cam: &Camera, scene_ev: f32, width: u32, height: u32, samples: f32) -> DevelopUniform {
        const MID_DENSITY: f32 = 0.65;
        const PAPER_BLACK: f32 = 2.1;
        let film = self.film();
        let filter = FILTERS[self.filter.min(FILTERS.len() - 1)].1;
        let tone = &TONES[self.tone.min(TONES.len() - 1)];

        let mut spectral = [0.0; 3];
        for c in 0..3 {
            spectral[c] = film.spectral[c] * filter[c];
        }
        let passed: f32 = spectral.iter().sum();
        let passed = if film.saturation > 0.0 { passed / 3.0 } else { passed };
        let filter_gain = if self.filter_compensate { 1.0 / passed.max(1e-4) } else { 1.0 };
        let exposure = self.exposure_error(cam, scene_ev).exp2() * filter_gain;

        // Film curve: a logistic in log exposure, with the wanted slope at middle grey.
        let gamma = film.gamma * (1.0 + 0.13 * self.push).max(0.3);
        let s = MID_DENSITY / film.range;
        let film_k = gamma / (film.range * s * (1.0 - s));
        let film_offset = (1.0 / s - 1.0).ln();

        // Paper curve, with the enlarger set so middle grey prints at 18%.
        let paper_k = 2.4 + self.grade.clamp(0.0, 5.0);
        let grey: f32 = -(0.18f32.log10());
        let paper_mid = -(PAPER_BLACK / grey - 1.0).ln() / paper_k - self.print * std::f32::consts::LOG10_2;

        let gate = cam.gate();
        let pixel_mm = gate.x / width as f32;
        let push_grain = (1.0 + 0.18 * self.push).max(0.4);
        DevelopUniform {
            spectral: [spectral[0], spectral[1], spectral[2], exposure],
            film: [film.range, film_k, film_offset, MID_DENSITY],
            paper: [PAPER_BLACK, paper_k, paper_mid, self.edge_burn],
            grain: [film.rms * 0.001 * self.grain * push_grain, film.grain_um * 0.001 * self.grain_size.max(0.05), pixel_mm, self.seed as f32],
            scatter: [
                (film.halation * self.halation).clamp(0.0, 0.5),
                (cam.lens().veil * cam.breaks().aberration + self.glow).clamp(0.0, 0.5),
                samples.max(1.0),
                0.0,
            ],
            size: [width as f32, height as f32, film.saturation, 0.0],
            shadow_tone: [tone.1[0], tone.1[1], tone.1[2], 0.0],
            light_tone: [tone.2[0], tone.2[1], tone.2[2], 0.0],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sunny_sixteen() {
        let cam = Camera { f_number: 16.0, shutter: 1.0 / 400.0, focus: 10_000.0, ..Default::default() };
        // EV100 15 is full sun; ISO 400 at 1/400 and f/16 should be about right.
        assert!(Develop::default().exposure_error(&cam, 15.0).abs() < 0.5);
    }

    #[test]
    fn long_exposures_lose_speed() {
        let d = Develop::default();
        assert_eq!(d.reciprocity_loss(0.5), 0.0);
        assert!(d.reciprocity_loss(60.0) > 1.0);
    }
}
