//! Mesh versions of the figure, the stage and the shelf of props.

use super::{
    mesh::{Mesh, Model},
    procedural::{Rng, MANNEQUIN_ARMS, MANNEQUIN_HEIGHT},
    props::{backdrop_at, Prop, PLINTH, TUBE},
    rig,
    shapes::{bake, Maker},
};
use glam::{Mat3, Quat, Vec3};
use std::f32::consts::{PI, TAU};

const BLACK: Vec3 = Vec3::splat(0.05);

macro_rules! asset {
    ($name:literal) => {
        Mesh::built_in(include_bytes!(concat!("../../assets/", $name, ".mesh")), 0.0)
    };
}

impl Prop {
    pub fn has_mesh(self) -> bool {
        !matches!(self, Prop::Stars | Prop::FairyLights)
    }

    pub fn model(self) -> Model {
        let lit = |mesh: Mesh| Model { splats: self.flames(), mesh: Some(mesh) };
        match self {
            Prop::Bust => {
                let mut mesh = asset!("bust");
                mesh.corners.splats.iter_mut().for_each(|s| s.position.y += PLINTH.y * 2.0);
                mesh.append(bake(plinth));
                mesh.into()
            }
            Prop::Statue => asset!("statue").into(),
            Prop::Clock => asset!("clock").into(),
            Prop::RockingChair => asset!("rocking_chair").into(),
            Prop::CoveredCar => asset!("covered_car").into(),
            Prop::Tree => asset!("tree").into(),
            Prop::Lantern => lit(asset!("lantern")),
            Prop::StreetLamp => lit(asset!("street_lamp")),
            Prop::Ball => bake(|m| ball(m, Vec3::Y * 0.3, 0.3, Vec3::splat(0.6))).into(),
            Prop::Plinth => bake(plinth).into(),
            Prop::Bulb => lit(bake(|m| {
                m.tube(Vec3::Y * 0.025, Vec3::Y * 0.105, 0.014, BLACK * 2.0);
                m.tube(Vec3::Y * 0.1, Vec3::Y * 1.7, 0.003, BLACK);
            })),
            Prop::Candle => lit(bake(|m| {
                m.lathe(Vec3::ZERO, &|v| (v * 0.21, 0.022), 2, &|_| Vec3::splat(0.75));
                m.lathe(Vec3::Y * 0.21, &|v| (0.0, 0.022 * (1.0 - v)), 2, &|_| Vec3::splat(0.75));
            })),
            Prop::Tube => bake(|m| {
                m.glows = true;
                m.tube(Vec3::ZERO, Vec3::Y * TUBE, 0.013, Vec3::ONE);
            })
            .into(),
            Prop::Backdrop => {
                let mut mesh = bake(|m| m.fine(6, 60, &backdrop_at, &|_, _| Some(Vec3::splat(0.7))));
                mesh.corners.splats.iter_mut().for_each(|s| s.shade = 2.35);
                mesh.into()
            }
            Prop::Stairs => bake(|m| {
                const RISE: f32 = 0.17;
                const RUN: f32 = 0.28;
                for i in 0..9 {
                    let half = Vec3::new(0.7, RISE * (i + 1) as f32 * 0.5, RUN * 0.5);
                    m.block(Vec3::new(0.0, half.y, -RUN * i as f32), half, &|_| Vec3::splat(0.45));
                }
            })
            .into(),
            Prop::FairyLights | Prop::Stars => self.cloud().into(),
        }
    }
}

fn plinth(m: &mut Maker) {
    m.block(Vec3::Y * PLINTH.y, PLINTH, &|_| Vec3::splat(0.5));
}

fn ball(m: &mut Maker, centre: Vec3, r: f32, color: Vec3) {
    m.lathe(centre, &|v| (-(v * PI).cos() * r, (v * PI).sin() * r), 12, &|_| color);
}

/// Floorboards under a pool of light, and a row of columns.
pub fn stage() -> Mesh {
    const BOARD: f32 = 0.192;
    const HALF: f32 = 6.0;
    let tones: Vec<f32> = (0..64).map(|i| Rng::new(1000 + i).f()).collect();
    let mut floor = bake(|m| {
        // In pieces, because the light is kept at the corners.
        for i in 0..144 {
            let corner = Vec3::new((i % 12) as f32 - HALF, 0.0, HALF - (i / 12) as f32);
            m.flat(corner, Vec3::X, -Vec3::Z, &|p| {
                let x = (p.x + HALF) / BOARD;
                let gap = if x.fract() * BOARD < 0.012 { 0.3 } else { 1.0 };
                let tone = tones[(x as usize).min(63)];
                let grain = 1.0 + 0.08 * ((p.x * 210.0 + (p.z * 2.3 + tone * 40.0).sin() * 2.0).sin() * (p.x * 87.0 + p.z * 1.1).sin());
                Some(Vec3::splat((0.10 + 0.16 * tone) * gap * grain))
            });
        }
    });
    for s in &mut floor.corners.splats {
        let p = s.position;
        s.shade = 2.12 + (-(p.x * p.x + p.z * p.z) / 14.0).exp();
    }
    floor.append(bake(|m| {
        for column in 0..5 {
            m.lathe(Vec3::new(-4.0 + 2.0 * column as f32, 0.0, -4.0), &|v| (v * 3.4, 0.18), 4, &|_| Vec3::splat(0.42));
        }
    }));
    floor
}

/// The same figure as `procedural::mannequin`.
pub fn mannequin(dress: bool) -> Mesh {
    let rest = rig::template(MANNEQUIN_HEIGHT, MANNEQUIN_ARMS);
    let h = MANNEQUIN_HEIGHT;
    bake(|m| {
        for bone in 0..rig::BONES {
            let (a, b) = (rest[bone], rest[rig::TIP[bone]]);
            let r0 = rig::RADIUS[bone] * h;
            let r1 = if (5..rig::BONES).contains(&bone) { r0 * 0.72 } else { r0 * 0.92 };
            let frame = Mat3::from_quat(Quat::from_rotation_arc(Vec3::Y, (b - a).normalize_or(Vec3::Y)));
            let length = a.distance(b);
            let skin = if dress && !matches!(bone, 3..=10 | 12 | 13 | 15 | 16) { 0.10 } else { 0.55 };
            // Two half balls with a taper between them.
            let outline = move |v: f32| {
                let s = v * 3.0;
                if s < 1.0 {
                    let a = (1.0 - s) * PI * 0.5;
                    (-r0 * a.sin(), r0 * a.cos())
                } else if s < 2.0 {
                    ((s - 1.0) * length, r0 + (r1 - r0) * (s - 1.0))
                } else {
                    let a = (s - 2.0) * PI * 0.5;
                    (length + r1 * a.sin(), r1 * a.cos())
                }
            };
            let first = m.corners();
            let torso = bone <= rig::CHEST;
            m.fine(16, 18, &|u, v| {
                let (y, r) = outline(v);
                let mut p = frame * Vec3::new((u * TAU).sin() * r, y, (u * TAU).cos() * r);
                if torso {
                    p.x *= 1.12;
                    p.z *= 0.72;
                }
                a + p
            }, &|_, _| Some(Vec3::new(1.05, 0.95, 0.88) * skin));
            m.bend(first, |_, _| (bone as u8, 0.0));
        }
        if !dress {
            return;
        }
        let waist = rest[rig::HIPS].y + 0.03 * h;
        let first = m.corners();
        m.fine(88, 12, &|u, v| {
            let (angle, drop) = (-u * TAU, 1.0 - v);
            let radius = h * (0.085 + 0.135 * drop) * (1.0 + 0.09 * drop * (angle * 11.0).sin());
            Vec3::new(angle.cos() * radius, waist - drop * 0.40 * h, angle.sin() * radius)
        }, &|_, _| Some(Vec3::splat(0.62)));
        m.bend(first, |_, uv| (rig::HIPS as u8, (1.0f32 - uv.y).powi(2)));

        let first = m.corners();
        let top = rest[rig::HEAD] + Vec3::Y * 0.075 * h;
        m.fine(24, 8, &|u, v| {
            let (angle, drop) = ((0.10 + 0.80 * u) * PI, 1.0 - v);
            let out = Vec3::new(angle.cos(), 0.0, -angle.sin());
            top + out * h * (0.052 + 0.02 * drop) - Vec3::Y * drop * 0.28 * h
        }, &|p, _| {
            // Strands of different length, thinner towards the ends.
            let d = p - top;
            let strand = d.z.atan2(d.x) * 90.0;
            let own = ((strand.floor() * 12.9).sin() * 437.5).fract().abs();
            let drop = -d.y / (0.28 * h);
            let across = (strand.fract().abs() - 0.5).abs() * 2.0;
            (across < 1.25 - drop * 0.9 && drop < 0.7 + 0.3 * own).then(|| Vec3::splat(0.05 + 0.09 * own))
        });
        m.bend(first, |_, uv| (rig::HEAD as u8, 1.0 - uv.y));
    })
}
