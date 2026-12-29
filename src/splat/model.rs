//! Readers for ordinary 3D models: .glb, .gltf, .obj and .stl.

use super::{mesh::{linear, Mesh, Triangle}, GLOWS};
use anyhow::{bail, ensure, Context, Result};
use glam::{Mat3, Mat4, Quat, Vec2, Vec3, Vec4};
use image::RgbaImage;
use std::{collections::HashMap, path::Path};

pub const FORMATS: &[&str] = &["glb", "gltf", "obj", "stl"];
const PLAIN: Vec3 = Vec3::splat(0.55);

fn extension(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

pub fn is_model(path: &Path) -> bool {
    FORMATS.contains(&extension(path).as_str())
}

/// `turn` is applied to the whole model, to stand it upright.
pub fn load(path: &Path, turn: Quat) -> Result<Mesh> {
    let mut mesh = match extension(path).as_str() {
        "glb" | "gltf" => read_gltf(path)?,
        "obj" => obj(path)?,
        "stl" => {
            let bytes = std::fs::read(path).with_context(|| format!("could not read {}", path.display()))?;
            let mut mesh = Mesh::default();
            mesh.push(&stl(&bytes)?, 0.0, 1.0, None, None);
            mesh
        }
        other => bail!("unsupported model format .{other}"),
    };
    ensure!(!mesh.indices.is_empty(), "the file contains no triangles");
    ensure!(mesh.corners.splats.iter().all(|s| s.position.is_finite()), "the file contains broken numbers");
    for s in &mut mesh.corners.splats {
        s.position = turn * s.position;
        s.rotation = turn * s.rotation;
    }
    Ok(mesh)
}

fn read_gltf(path: &Path) -> Result<Mesh> {
    let (doc, buffers, pictures) = gltf::import(path).with_context(|| format!("could not read {}", path.display()))?;
    let pictures: Vec<Option<RgbaImage>> = pictures.into_iter().map(rgba).collect();
    let mut places = vec![Mat4::IDENTITY; doc.nodes().count()];
    let mut todo: Vec<(gltf::Node, Mat4)> = match doc.default_scene().or_else(|| doc.scenes().next()) {
        Some(scene) => scene.nodes().map(|n| (n, Mat4::IDENTITY)).collect(),
        None => bail!("the file contains no scene"),
    };
    let mut order = Vec::new();
    while let Some((node, parent)) = todo.pop() {
        let place = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        places[node.index()] = place;
        todo.extend(node.children().map(|c| (c, place)));
        order.push(node);
        ensure!(order.len() <= places.len(), "the parts of the file contain each other");
    }

    let mut out = Mesh::default();
    for node in order {
        let Some(mesh) = node.mesh() else { continue };
        // Figures are placed by their bones alone.
        let bones: Option<Vec<Mat4>> = node.skin().map(|skin| {
            let inverse: Vec<Mat4> = skin.reader(|b| Some(&buffers[b.index()])).read_inverse_bind_matrices().map(|m| m.map(|m| Mat4::from_cols_array_2d(&m)).collect()).unwrap_or_default();
            skin.joints().enumerate().map(|(i, j)| places[j.index()] * inverse.get(i).copied().unwrap_or(Mat4::IDENTITY)).collect()
        });
        for part in mesh.primitives() {
            use gltf::mesh::Mode;
            let reader = part.reader(|b| Some(&buffers[b.index()]));
            let Some(positions) = reader.read_positions() else { continue };
            let positions: Vec<Vec3> = positions.map(Vec3::from).collect();
            let normals: Option<Vec<Vec3>> = reader.read_normals().map(|n| n.map(Vec3::from).collect());
            let look = part.material().pbr_metallic_roughness();
            let set = look.base_color_texture().map_or(0, |t| t.tex_coord());
            let uv: Vec<Vec2> = reader.read_tex_coords(set).map(|t| t.into_f32().map(Vec2::from).collect()).unwrap_or_default();
            let tints: Vec<Vec4> = reader.read_colors(0).map(|c| c.into_rgba_f32().map(Vec4::from).collect()).unwrap_or_default();
            let skin: Option<Vec<([u16; 4], [f32; 4])>> = reader.read_joints(0).zip(reader.read_weights(0)).map(|(j, w)| j.into_u16().zip(w.into_f32()).collect());
            let indices: Vec<u32> = reader.read_indices().map_or_else(|| (0..positions.len() as u32).collect(), |i| i.into_u32().collect());
            let indices: Vec<[u32; 3]> = match part.mode() {
                Mode::Triangles => indices.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect(),
                Mode::TriangleStrip => indices.windows(3).enumerate().map(|(i, t)| if i % 2 == 0 { [t[0], t[1], t[2]] } else { [t[1], t[0], t[2]] }).collect(),
                Mode::TriangleFan => indices.windows(2).skip(1).map(|t| [indices[0], t[0], t[1]]).collect(),
                _ => continue,
            };

            let factor = Vec4::from(look.base_color_factor());
            let glow = Vec3::from(part.material().emissive_factor());
            // Glowing pictures are drawn as the plain surface they lie on.
            let glows = glow.max_element() > 0.0 && part.material().emissive_texture().is_none();
            let color = if glows { glow } else { factor.truncate() };
            let place = |i: u32| {
                let own = match (&bones, &skin) {
                    (Some(bones), Some(skin)) => skin.get(i as usize).map(|(j, w)| (0..4).map(|k| bones.get(j[k] as usize).copied().unwrap_or(Mat4::IDENTITY) * w[k]).fold(Mat4::ZERO, |a, b| a + b)),
                    _ => None,
                };
                own.unwrap_or(places[node.index()])
            };
            let mut triangles = Vec::with_capacity(indices.len());
            for t in indices {
                if t.iter().any(|&i| i as usize >= positions.len()) {
                    bail!("a triangle points outside its mesh");
                }
                let m = t.map(place);
                let at: [Vec3; 3] = std::array::from_fn(|k| m[k].transform_point3(positions[t[k] as usize]));
                let normal = normals.as_ref().filter(|n| n.len() == positions.len()).map(|n| {
                    std::array::from_fn(|k| (Mat3::from_mat4(m[k]).inverse().transpose() * n[t[k] as usize]).normalize_or((at[1] - at[0]).cross(at[2] - at[0])))
                });
                triangles.push(Triangle {
                    at,
                    normal,
                    uv: t.map(|i| uv.get(i as usize).copied().unwrap_or_default()),
                    color: t.map(|i| color * tints.get(i as usize).map_or(Vec3::ONE, |c| c.truncate())),
                });
            }
            let picture = |t: gltf::Texture| pictures[t.source().index()].clone();
            let mut base = look.base_color_texture().filter(|_| !glows).and_then(|t| picture(t.texture()));
            let solid = part.material().alpha_mode() == gltf::material::AlphaMode::Opaque;
            if let Some(base) = base.as_mut().filter(|_| solid) {
                base.pixels_mut().for_each(|p| p[3] = 255);
            }
            let relief = part.material().normal_texture().filter(|t| t.tex_coord() == set).and_then(|t| picture(t.texture()));
            out.push(&triangles, if glows { GLOWS } else { 0.0 }, if solid { 1.0 } else { factor.w }, base, relief);
        }
    }
    Ok(out)
}

fn rgba(data: gltf::image::Data) -> Option<RgbaImage> {
    use gltf::image::Format::*;
    let one = |v: &[u8]| -> Option<[u8; 4]> {
        Some(match (data.format, v) {
            (R8, &[r]) => [r, r, r, 255],
            (R8G8, &[r, g]) => [r, g, 0, 255],
            (R8G8B8, &[r, g, b]) => [r, g, b, 255],
            (R8G8B8A8, &[r, g, b, a]) => [r, g, b, a],
            // The high byte of each number is enough.
            (R16, &[_, r]) => [r, r, r, 255],
            (R16G16, &[_, r, _, g]) => [r, g, 0, 255],
            (R16G16B16, &[_, r, _, g, _, b]) => [r, g, b, 255],
            (R16G16B16A16, &[_, r, _, g, _, b, _, a]) => [r, g, b, a],
            _ => return None,
        })
    };
    let size = data.pixels.len() / (data.width as usize * data.height as usize).max(1);
    let pixels: Option<Vec<[u8; 4]>> = data.pixels.chunks_exact(size.max(1)).map(one).collect();
    RgbaImage::from_raw(data.width, data.height, pixels?.concat())
}

struct Look {
    color: Vec3,
    alpha: f32,
    glow: Vec3,
    picture: Option<RgbaImage>,
}

impl Default for Look {
    fn default() -> Self {
        Self { color: PLAIN, alpha: 1.0, glow: Vec3::ZERO, picture: None }
    }
}

fn numbers<const N: usize>(words: &str) -> Option<[f32; N]> {
    let mut v = words.split_whitespace().map(|w| w.parse::<f32>().ok());
    let mut out = [0.0; N];
    for o in &mut out {
        *o = v.next()??;
    }
    Some(out)
}

fn text(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path).with_context(|| format!("could not read {}", path.display()))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn looks(path: &Path) -> Result<HashMap<String, Look>> {
    let mut out: HashMap<String, Look> = HashMap::new();
    let mut now = String::new();
    for line in text(path)?.lines() {
        let Some((word, rest)) = line.trim().split_once(char::is_whitespace) else { continue };
        let rest = rest.trim();
        if word == "newmtl" {
            now = rest.into();
        }
        let look = out.entry(now.clone()).or_default();
        match word {
            // These are meant for the screen.
            "Kd" => look.color = numbers(rest).map_or(PLAIN, |v| linear(v.into())),
            "Ke" => look.glow = numbers(rest).map_or(Vec3::ZERO, |v| linear(v.into())),
            "d" => look.alpha = numbers::<1>(rest).map_or(1.0, |v| v[0]),
            "Tr" => look.alpha = numbers::<1>(rest).map_or(1.0, |v| 1.0 - v[0]),
            "map_Kd" => {
                // Options come first; names may contain spaces.
                let folder = path.parent().unwrap_or(Path::new("."));
                let last = rest.rsplit(char::is_whitespace).next().unwrap_or(rest);
                look.picture = [rest, last].iter().find_map(|name| image::open(folder.join(name.replace('\\', "/"))).ok()).map(|p| p.into_rgba8());
                if look.picture.is_some() && look.color == Vec3::ZERO {
                    look.color = Vec3::ONE;
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

fn obj(path: &Path) -> Result<Mesh> {
    let text = text(path)?;
    let (mut points, mut uv, mut normals) = (Vec::<Vec3>::new(), Vec::<Vec2>::new(), Vec::<Vec3>::new());
    let mut known: HashMap<String, Look> = HashMap::new();
    let mut parts: HashMap<String, Vec<Triangle>> = HashMap::new();
    let mut now = String::new();
    for line in text.lines() {
        let Some((word, rest)) = line.trim().split_once(char::is_whitespace) else { continue };
        let broken = || format!("cannot read the line '{}'", line.trim());
        match word {
            "v" => points.push(Vec3::from(numbers::<3>(rest).with_context(broken)?)),
            // Counted from the bottom, unlike in pictures.
            "vt" => uv.push(numbers::<2>(rest).map_or(Vec2::ZERO, |[u, v]| Vec2::new(u, 1.0 - v))),
            "vn" => normals.push(Vec3::from(numbers::<3>(rest).with_context(broken)?)),
            "usemtl" => now = rest.trim().into(),
            "mtllib" => {
                // Without its materials a model is still worth showing.
                if let Ok(more) = looks(&path.with_file_name(rest.trim())) {
                    known.extend(more);
                }
            }
            "f" => {
                // Negative numbers count back from the newest.
                let find = |word: Option<&str>, n: usize| -> Option<usize> {
                    let i = word?.parse::<i64>().ok()?;
                    let i = if i < 0 { n as i64 + i } else { i - 1 };
                    (0..n as i64).contains(&i).then_some(i as usize)
                };
                let mut corners = Vec::new();
                for c in rest.split_whitespace().take_while(|c| !c.starts_with('#')) {
                    let mut c = c.split('/');
                    let p = find(c.next(), points.len()).with_context(broken)?;
                    let t = find(c.next(), uv.len()).map_or(Vec2::ZERO, |i| uv[i]);
                    corners.push((points[p], t, find(c.next(), normals.len()).map(|i| normals[i])));
                }
                let color = known.get(&now).map_or(PLAIN, |l| if l.glow.max_element() > 0.0 { l.glow } else { l.color });
                let part = parts.entry(now.clone()).or_default();
                for k in 1..corners.len().saturating_sub(1) {
                    let t = [corners[0], corners[k], corners[k + 1]];
                    let normal = if let [Some(a), Some(b), Some(c)] = t.map(|c| c.2) { Some([a, b, c]) } else { None };
                    part.push(Triangle { at: t.map(|c| c.0), normal, uv: t.map(|c| c.1), color: [color; 3] });
                }
            }
            _ => {}
        }
    }
    let mut mesh = Mesh::default();
    let mut parts: Vec<_> = parts.into_iter().collect();
    parts.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, triangles) in parts {
        let look = known.remove(&name).unwrap_or_default();
        let glows = look.glow.max_element() > 0.0;
        mesh.push(&triangles, if glows { GLOWS } else { 0.0 }, look.alpha, look.picture.filter(|_| !glows), None);
    }
    Ok(mesh)
}

fn stl(bytes: &[u8]) -> Result<Vec<Triangle>> {
    let one = |at: [Vec3; 3]| Triangle { at, normal: None, uv: [Vec2::ZERO; 3], color: [PLAIN; 3] };
    // Some binary files begin with "solid" too, so go by the size.
    let count = bytes.get(80..84).map_or(0, |n| u32::from_le_bytes(n.try_into().unwrap()) as usize);
    let turned = |v: [f32; 3]| Vec3::new(v[0], v[2], -v[1]);
    if count > 0 && bytes.len() >= 84 + count * 50 {
        return Ok(bytes[84..84 + count * 50]
            .chunks_exact(50)
            .map(|t| {
                let f = |i: usize| f32::from_le_bytes(t[i * 4..i * 4 + 4].try_into().unwrap());
                one(std::array::from_fn(|k| turned([f(3 + k * 3), f(4 + k * 3), f(5 + k * 3)])))
            })
            .collect());
    }
    let text = String::from_utf8_lossy(bytes);
    let points: Option<Vec<Vec3>> = text.lines().filter_map(|l| l.trim().strip_prefix("vertex")).map(|l| numbers::<3>(l).map(turned)).collect();
    let points = points.context("not an .stl file")?;
    ensure!(!points.is_empty(), "not an .stl file");
    Ok(points.chunks_exact(3).map(|t| one([t[0], t[1], t[2]])).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("reiteration-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn reads_obj_with_materials() {
        let at = folder("obj");
        std::fs::write(at.join("a.mtl"), "newmtl red\nKd 1 0 0\nmap_Kd dots.png\nnewmtl lamp\nKe 1 1 1\n").unwrap();
        RgbaImage::from_pixel(4, 2, image::Rgba([9, 8, 7, 255])).save(at.join("dots.png")).unwrap();
        // A square with counted-back corners, and a triangle that glows.
        std::fs::write(at.join("a.obj"), "mtllib a.mtl\nv 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvt 0 0\nvt 1 1\nusemtl red\nf -4/1 -3/1 -2/2 -1/2\nusemtl lamp\nf 1 2 3\n").unwrap();
        let mesh = load(&at.join("a.obj"), Quat::IDENTITY).unwrap();
        std::fs::remove_dir_all(&at).unwrap();
        assert_eq!((mesh.parts.len(), mesh.indices.len()), (2, 9));
        let [lamp, red] = &mesh.parts[..] else { panic!() };
        assert_eq!(red.color.as_ref().unwrap().dimensions(), (4, 2));
        let corner = |p: &super::super::mesh::Part| mesh.corners.splats[mesh.indices[p.indices.start as usize] as usize];
        assert_eq!((corner(red).color, corner(lamp).shade), (Vec3::X, GLOWS));
        assert!((corner(red).rotation * Vec3::Z - Vec3::Z).length() < 1e-5);
        assert_eq!(mesh.uv[mesh.indices[red.indices.start as usize] as usize], Vec2::new(0.0, 1.0));
    }

    #[test]
    fn reads_both_kinds_of_stl() {
        let written = "solid x\nfacet normal 0 0 1\nouter loop\nvertex 0 0 2\nvertex 1 0 2\nvertex 0 1 2\nendloop\nendfacet\nendsolid";
        let mut binary = vec![0u8; 80];
        binary.extend(1u32.to_le_bytes());
        for v in [0.0f32, 0.0, 1.0, 0.0, 0.0, 2.0, 1.0, 0.0, 2.0, 0.0, 1.0, 2.0] {
            binary.extend(v.to_le_bytes());
        }
        binary.extend([0, 0]);
        for bytes in [written.as_bytes(), &binary] {
            let t = stl(bytes).unwrap();
            assert_eq!(t.len(), 1);
            // These files count upwards along z.
            assert_eq!(t[0].at, [Vec3::new(0.0, 2.0, 0.0), Vec3::new(1.0, 2.0, 0.0), Vec3::new(0.0, 2.0, -1.0)]);
        }
        assert!(stl(b"hello").is_err());
    }

    #[test]
    fn reads_gltf_with_places_and_bones() {
        // One triangle, drawn by a node that is moved and one that hangs on a bone.
        let mut data = Vec::new();
        for v in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
            data.extend(v.to_le_bytes());
        }
        data.extend([0u8; 12]);
        for _ in 0..3 {
            for v in [1.0f32, 0.0, 0.0, 0.0] {
                data.extend(v.to_le_bytes());
            }
        }
        let at = folder("gltf");
        std::fs::write(at.join("a.bin"), &data).unwrap();
        std::fs::write(at.join("a.gltf"), r#"{"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0,1,2]}],
            "nodes":[{"mesh":0,"translation":[5,0,0]},{"mesh":1,"skin":0,"translation":[99,0,0]},{"translation":[0,7,0],"scale":[2,2,2]}],
            "skins":[{"joints":[2]}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0}}]},{"primitives":[{"attributes":{"POSITION":0,"JOINTS_0":1,"WEIGHTS_0":2}}]}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]},{"bufferView":1,"componentType":5121,"count":3,"type":"VEC4"},{"bufferView":2,"componentType":5126,"count":3,"type":"VEC4"}],
            "bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":12},{"buffer":0,"byteOffset":48,"byteLength":48}],
            "buffers":[{"uri":"a.bin","byteLength":96}]}"#).unwrap();
        let mesh = load(&at.join("a.gltf"), Quat::IDENTITY).unwrap();
        std::fs::remove_dir_all(&at).unwrap();
        let mut seen: Vec<Vec3> = mesh.corners.splats.iter().map(|s| s.position).collect();
        seen.sort_by(|a, b| a.to_array().partial_cmp(&b.to_array()).unwrap());
        assert_eq!(seen, [[0.0, 7.0, 0.0], [0.0, 9.0, 0.0], [2.0, 7.0, 0.0], [5.0, 0.0, 0.0], [5.0, 1.0, 0.0], [6.0, 0.0, 0.0]].map(Vec3::from));
    }
}
