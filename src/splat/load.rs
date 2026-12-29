//! Readers for .ply (3DGS), .splat and .spz.
//!
//! Only the base colour is used. View-dependent harmonics are skipped: they
//! are baked for the capture pose and turn wrong once a splat starts moving.

use super::{Cloud, Splat};
use anyhow::{bail, ensure, Context, Result};
use glam::{Quat, Vec3};
use std::{io::Read, path::Path};

const SH_C0: f32 = 0.282_094_8;

/// `turn` is applied to the whole capture, to stand it upright.
pub fn load(path: &Path, turn: Quat) -> Result<Cloud> {
    let bytes = std::fs::read(path).with_context(|| format!("could not read {}", path.display()))?;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let mut splats = match ext.as_str() {
        "ply" => ply(&bytes)?,
        "splat" => dot_splat(&bytes)?,
        "spz" => spz(&bytes)?,
        _ => bail!("unsupported splat format .{ext} (use .ply, .splat or .spz)"),
    };
    splats.retain(|s| s.position.is_finite() && s.scale.is_finite() && s.rotation.is_finite() && s.color.is_finite() && s.alpha > 0.004);
    ensure!(!splats.is_empty(), "the file contains no visible splats");
    for s in &mut splats {
        s.position = turn * s.position;
        s.rotation = turn * s.rotation;
    }
    Ok(Cloud { splats })
}

/// A .spz from assets/: bare surface colour, with local Z pointing outwards.
/// What is fully opaque there gives light itself; everything else is a little less.
pub fn built_in(bytes: &[u8]) -> Vec<Splat> {
    let mut splats = spz(bytes).expect("built-in splats are sound");
    for s in &mut splats {
        if s.alpha >= 1.0 {
            s.shade = super::GLOWS;
        } else {
            s.shade = super::procedural::studio_light(s.rotation * Vec3::Z);
            s.color *= s.shade;
        }
    }
    splats
}

/// Captures are trained on display values, the camera needs linear light.
fn linear(c: Vec3) -> Vec3 {
    c.clamp(Vec3::ZERO, Vec3::splat(4.0)).powf(2.2)
}

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

fn unit(q: Quat) -> Quat {
    if q.length_squared() > 1e-12 { q.normalize() } else { Quat::IDENTITY }
}

fn ply(bytes: &[u8]) -> Result<Vec<Splat>> {
    const END: &[u8] = b"end_header";
    let end = bytes.windows(END.len()).position(|w| w == END).context("not a PLY file")?;
    let newline = bytes[end..].iter().position(|&b| b == b'\n').context("truncated PLY header")?;
    let header = std::str::from_utf8(&bytes[..end])?;
    let body = &bytes[end + newline + 1..];
    ensure!(header.contains("binary_little_endian"), "only binary little-endian PLY files are supported");

    let (mut count, mut stride) = (0usize, 0usize);
    let mut in_vertex = false;
    let mut seen_vertex = false;
    let mut properties: Vec<(String, String, usize)> = Vec::new();
    for line in header.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            ["element", name, n] => {
                in_vertex = *name == "vertex";
                if in_vertex {
                    count = n.parse()?;
                    seen_vertex = true;
                } else if !seen_vertex {
                    bail!("this PLY variant ({name} first, probably compressed) is not supported; export a standard 3DGS PLY");
                }
            }
            ["property", kind, name] if in_vertex => {
                let size = match *kind {
                    "char" | "uchar" | "int8" | "uint8" => 1,
                    "short" | "ushort" | "int16" | "uint16" => 2,
                    "int" | "uint" | "int32" | "uint32" | "float" | "float32" => 4,
                    "double" | "float64" => 8,
                    other => bail!("unknown PLY type {other}"),
                };
                properties.push((name.to_string(), kind.to_string(), stride));
                stride += size;
            }
            _ => {}
        }
    }
    ensure!(count > 0 && stride > 0, "PLY has no vertices");
    ensure!(body.len() >= count.checked_mul(stride).context("bad PLY size")?, "PLY file is truncated");

    let float = |name: &str| properties.iter().find(|p| p.0 == name && matches!(p.1.as_str(), "float" | "float32")).map(|p| p.2);
    let need = |name: &str| float(name).with_context(|| format!("PLY has no '{name}': it is a point cloud, not a gaussian splat"));
    let position = [need("x")?, need("y")?, need("z")?];
    let color = [need("f_dc_0")?, need("f_dc_1")?, need("f_dc_2")?];
    let scale = [need("scale_0")?, need("scale_1")?, need("scale_2")?];
    let rotation = [need("rot_0")?, need("rot_1")?, need("rot_2")?, need("rot_3")?];
    let opacity = need("opacity")?;

    Ok(body
        .chunks_exact(stride)
        .take(count)
        .map(|row| {
            let f = |at: usize| f32::from_le_bytes(row[at..at + 4].try_into().unwrap());
            let v = |at: [usize; 3]| Vec3::new(f(at[0]), f(at[1]), f(at[2]));
            Splat {
                position: v(position),
                rotation: unit(Quat::from_xyzw(f(rotation[1]), f(rotation[2]), f(rotation[3]), f(rotation[0]))),
                scale: v(scale).exp(),
                color: linear(v(color) * SH_C0 + 0.5),
                alpha: sigmoid(f(opacity)),
                ..Default::default()
            }
        })
        .collect())
}

fn dot_splat(bytes: &[u8]) -> Result<Vec<Splat>> {
    ensure!(!bytes.is_empty() && bytes.len() % 32 == 0, "not a .splat file");
    Ok(bytes
        .chunks_exact(32)
        .map(|row| {
            let f = |i: usize| f32::from_le_bytes(row[i * 4..i * 4 + 4].try_into().unwrap());
            let r = |i: usize| (row[28 + i] as f32 - 128.0) / 128.0;
            Splat {
                position: Vec3::new(f(0), f(1), f(2)),
                scale: Vec3::new(f(3), f(4), f(5)),
                color: linear(Vec3::new(row[24] as f32, row[25] as f32, row[26] as f32) / 255.0),
                alpha: row[27] as f32 / 255.0,
                rotation: unit(Quat::from_xyzw(r(1), r(2), r(3), r(0))),
                ..Default::default()
            }
        })
        .collect())
}

fn spz(bytes: &[u8]) -> Result<Vec<Splat>> {
    let mut data = Vec::new();
    flate2::read::GzDecoder::new(bytes).read_to_end(&mut data).context("not an .spz file")?;
    ensure!(data.len() >= 16, "truncated .spz file");
    let word = |i: usize| u32::from_le_bytes(data[i * 4..i * 4 + 4].try_into().unwrap());
    ensure!(word(0) == 0x5053_474e, "not an .spz file");
    let (version, n, fraction) = (word(1), word(2) as usize, data[13]);
    ensure!(version == 2 || version == 3, "unsupported .spz version {version}");
    ensure!(fraction < 24, "bad .spz header");
    let rotation_size = if version == 3 { 4 } else { 3 };
    let needed = n.checked_mul(9 + 1 + 3 + 3 + rotation_size).context("bad .spz size")?;
    ensure!(data.len() - 16 >= needed, "truncated .spz file");

    let (positions, rest) = data[16..].split_at(n * 9);
    let (alphas, rest) = rest.split_at(n);
    let (colors, rest) = rest.split_at(n * 3);
    let (scales, rotations) = rest.split_at(n * 3);
    let unit_step = 1.0 / (1u32 << fraction) as f32;

    Ok((0..n)
        .map(|i| {
            let fixed = |axis: usize| {
                let b = &positions[i * 9 + axis * 3..];
                // Sign-extend 24 bits.
                (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 * unit_step
            };
            let c = |k: usize| (colors[i * 3 + k] as f32 / 255.0 - 0.5) / 0.15 * SH_C0 + 0.5;
            let s = |k: usize| (scales[i * 3 + k] as f32 / 16.0 - 10.0).exp();
            let r = &rotations[i * rotation_size..(i + 1) * rotation_size];
            let rotation = if version == 3 {
                smallest_three(u32::from_le_bytes([r[0], r[1], r[2], r[3]]))
            } else {
                let v = Vec3::new(r[0] as f32, r[1] as f32, r[2] as f32) / 127.5 - 1.0;
                Quat::from_xyzw(v.x, v.y, v.z, (1.0 - v.length_squared()).max(0.0).sqrt())
            };
            Splat {
                position: Vec3::new(fixed(0), fixed(1), fixed(2)),
                rotation: unit(rotation),
                scale: Vec3::new(s(0), s(1), s(2)),
                color: linear(Vec3::new(c(0), c(1), c(2))),
                alpha: alphas[i] as f32 / 255.0,
                ..Default::default()
            }
        })
        .collect())
}

fn smallest_three(mut bits: u32) -> Quat {
    let largest = (bits >> 30) as usize;
    let mut q = [0.0f32; 4];
    let mut sum = 0.0;
    for i in (0..4).rev().filter(|&i| i != largest) {
        let magnitude = (bits & 511) as f32 / 511.0 * std::f32::consts::FRAC_1_SQRT_2;
        q[i] = if bits >> 9 & 1 == 1 { -magnitude } else { magnitude };
        sum += q[i] * q[i];
        bits >>= 10;
    }
    q[largest] = (1.0 - sum).max(0.0).sqrt();
    Quat::from_array(q)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_minimal_ply() {
        let names = ["x", "y", "z", "f_dc_0", "f_dc_1", "f_dc_2", "opacity", "scale_0", "scale_1", "scale_2", "rot_0", "rot_1", "rot_2", "rot_3"];
        let mut file = String::from("ply\nformat binary_little_endian 1.0\nelement vertex 1\n");
        for n in names {
            file += &format!("property float {n}\n");
        }
        file += "end_header\n";
        let mut file = file.into_bytes();
        for v in [1.0f32, 2.0, 3.0, 0.0, 0.0, 0.0, 0.0, -2.0, -2.0, -2.0, 1.0, 0.0, 0.0, 0.0] {
            file.extend(v.to_le_bytes());
        }
        let s = ply(&file).unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].position, Vec3::new(1.0, 2.0, 3.0));
        assert!((s[0].alpha - 0.5).abs() < 1e-6);
        assert!((s[0].rotation.w - 1.0).abs() < 1e-6);
    }
}
