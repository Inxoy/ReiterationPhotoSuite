//! Motion capture: BVH and glTF animation, mapped onto the splat skeleton.

use super::body::BodyPose;
use crate::splat::rig::*;
use anyhow::{bail, ensure, Context, Result};
use glam::{Mat4, Quat, Vec3};
use std::path::Path;

struct Node {
    name: String,
    parent: Option<usize>,
    translation: Vec3,
    rotation: Quat,
    scale: Vec3,
    moves: Option<Track<Vec3>>,
    turns: Option<Track<Quat>>,
}

struct Track<T> {
    times: Vec<f32>,
    values: Vec<T>,
}

impl<T: Copy> Track<T> {
    fn at(&self, t: f32, mix: impl Fn(T, T, f32) -> T) -> T {
        let next = self.times.partition_point(|&k| k <= t);
        if next == 0 {
            return self.values[0];
        }
        if next >= self.times.len() {
            return *self.values.last().unwrap();
        }
        let (a, b) = (self.times[next - 1], self.times[next]);
        mix(self.values[next - 1], self.values[next], (t - a) / (b - a).max(1e-9))
    }
}

pub struct Clip {
    /// Parents always come before their children.
    nodes: Vec<Node>,
    map: [Option<usize>; JOINTS],
    rest_position: Vec<Vec3>,
    rest_rotation: Vec<Quat>,
    pub duration: f32,
}

impl Clip {
    pub fn load(path: &Path) -> Result<Self> {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let (nodes, duration) = match ext.as_str() {
            "bvh" => bvh(&std::fs::read_to_string(path)?)?,
            "glb" | "gltf" => gltf(path)?,
            _ => bail!("unsupported motion format .{ext} (use .bvh, .glb or .gltf)"),
        };
        Self::new(nodes, duration)
    }

    fn new(nodes: Vec<Node>, duration: f32) -> Result<Self> {
        let names: Vec<String> = nodes.iter().map(|n| simplify(&n.name)).collect();
        let mut map = [None; JOINTS];
        for (joint, slot) in map.iter_mut().enumerate() {
            *slot = candidates(joint).iter().find_map(|c| names.iter().position(|n| n == c));
        }
        // Some rigs have only one spine joint. Never use it twice.
        if map[SPINE] == map[CHEST] {
            map[SPINE] = None;
        }
        for joint in [HIPS, L_SHOULDER, R_SHOULDER, L_HIP, R_HIP] {
            ensure!(map[joint].is_some(), "could not find the {} in this skeleton (joints: {})", NAMES[joint], names.join(", "));
        }
        let mut clip = Self { nodes, map, rest_position: vec![], rest_rotation: vec![], duration: duration.max(1e-3) };
        let (positions, rotations) = clip.evaluate(None);
        clip.rest_position = positions;
        clip.rest_rotation = rotations;
        Ok(clip)
    }

    fn evaluate(&self, time: Option<f32>) -> (Vec<Vec3>, Vec<Quat>) {
        let mut world: Vec<Mat4> = Vec::with_capacity(self.nodes.len());
        let mut turns: Vec<Quat> = Vec::with_capacity(self.nodes.len());
        for n in &self.nodes {
            let translation = match (&n.moves, time) {
                (Some(k), Some(t)) => k.at(t, |a, b, f| a.lerp(b, f)),
                _ => n.translation,
            };
            let rotation = match (&n.turns, time) {
                (Some(k), Some(t)) => k.at(t, |a, b, f| a.slerp(b, f)),
                _ => n.rotation,
            };
            let local = Mat4::from_scale_rotation_translation(n.scale, rotation, translation);
            world.push(n.parent.map_or(local, |p| world[p] * local));
            turns.push(n.parent.map_or(rotation, |p| turns[p] * rotation).normalize());
        }
        (world.iter().map(|m| m.w_axis.truncate()).collect(), turns)
    }

    /// Pose `rest` like the clip at time `t`. Limb directions are matched
    /// rather than angles, so an A-pose capture can follow a T-pose recording.
    pub fn pose(&self, rest: &Rest, t: f32, travel: bool) -> BodyPose {
        let (position, rotation) = self.evaluate(Some(t));
        let hip_node = self.map[HIPS].unwrap();
        let floor_rest = rest[20].y.min(rest[21].y);

        let source_floor = self.map.iter().flatten().map(|&n| self.rest_position[n].y).fold(f32::INFINITY, f32::min);
        let ratio = (rest[HIPS].y - floor_rest) / (self.rest_position[hip_node].y - source_floor).max(1e-4);
        let start = self.evaluate(Some(0.0)).0[hip_node];
        let mut offset = (position[hip_node] - start) * ratio;
        if !travel {
            offset.x = 0.0;
            offset.z = 0.0;
        }
        let hips = Vec3::new(rest[HIPS].x + offset.x, floor_rest + position[hip_node].y * ratio, rest[HIPS].z + offset.z);

        let mut turn = [Quat::IDENTITY; BONES];
        for joint in 0..BONES {
            let Some(node) = self.map[joint] else {
                turn[joint] = turn[PARENT[joint]];
                continue;
            };
            let delta = rotation[node] * self.rest_rotation[node].inverse();
            // The torso has no single direction worth matching; limbs do.
            let matched = match self.map[TIP[joint]] {
                Some(tip) if joint >= L_SHOULDER => {
                    let source = (self.rest_position[tip] - self.rest_position[node]).normalize_or(Vec3::ZERO);
                    let target = (rest[TIP[joint]] - rest[joint]).normalize_or(Vec3::ZERO);
                    if source == Vec3::ZERO || target == Vec3::ZERO { Quat::IDENTITY } else { Quat::from_rotation_arc(target, source) }
                }
                _ => Quat::IDENTITY,
            };
            turn[joint] = (delta * matched).normalize();
        }
        BodyPose { hips, turn }
    }
}

fn simplify(name: &str) -> String {
    let name = name.rsplit(':').next().unwrap_or(name).to_ascii_lowercase();
    let name: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    name.strip_prefix("mixamorig").unwrap_or(&name).to_string()
}

/// Names used by Mixamo, CMU, Blender, Unreal and VRM-style skeletons, best first.
fn candidates(joint: usize) -> Vec<String> {
    let plain = |names: &[&str]| names.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let sided = |left: bool, names: &[&str]| {
        let (long, short) = if left { ("left", "l") } else { ("right", "r") };
        names
            .iter()
            .flat_map(|n| [format!("{long}{n}"), format!("{short}{n}"), format!("{n}{short}"), format!("{n}{long}")])
            .collect::<Vec<_>>()
    };
    match joint {
        HIPS => plain(&["hips", "hip", "pelvis", "root"]),
        SPINE => plain(&["spine", "spine01", "lowerback", "abdomen", "torso"]),
        CHEST => plain(&["spine2", "spine03", "upperchest", "chest", "spine1", "spine02", "thorax"]),
        NECK => plain(&["neck", "neck1", "neck01"]),
        HEAD => plain(&["head"]),
        17 => plain(&["headtopend", "headend", "headtop", "headnub"]),
        5 | 8 => sided(joint == 5, &["arm", "upperarm", "uparm", "shldr", "shoulder"]),
        6 | 9 => sided(joint == 6, &["forearm", "lowerarm", "lowarm", "elbow"]),
        7 | 10 => sided(joint == 7, &["hand", "wrist"]),
        18 | 19 => sided(joint == 18, &["handmiddle1", "middleproximal", "middle01", "handindex1", "fingerbase", "handend"]),
        11 | 14 => sided(joint == 11, &["upleg", "upperleg", "thigh", "hip"]),
        12 | 15 => sided(joint == 12, &["leg", "lowerleg", "lowleg", "shin", "calf", "knee"]),
        13 | 16 => sided(joint == 13, &["foot", "ankle"]),
        _ => sided(joint == 20, &["toebase", "toe", "toes", "ball", "footend"]),
    }
}

fn bvh(text: &str) -> Result<(Vec<Node>, f32)> {
    let mut words = text.split_whitespace();
    let mut nodes: Vec<Node> = Vec::new();
    let mut channels: Vec<(usize, String)> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let mut open: Option<usize> = None;
    ensure!(words.next().is_some_and(|w| w.eq_ignore_ascii_case("HIERARCHY")), "not a BVH file");
    loop {
        let word = words.next().context("BVH ended before its motion data")?;
        match word.to_ascii_uppercase().as_str() {
            "ROOT" | "JOINT" | "END" => {
                let mut name = words.next().context("joint without a name")?.to_string();
                let parent = stack.last().copied();
                if word.eq_ignore_ascii_case("END") {
                    name = format!("{} end", parent.map_or("", |p| nodes[p].name.as_str()));
                }
                nodes.push(Node { name, parent, translation: Vec3::ZERO, rotation: Quat::IDENTITY, scale: Vec3::ONE, moves: None, turns: None });
                open = Some(nodes.len() - 1);
            }
            "{" => stack.push(open.take().context("unexpected { in BVH")?),
            "}" => {
                stack.pop().context("unexpected } in BVH")?;
            }
            "OFFSET" => {
                let mut v = [0.0f32; 3];
                for x in &mut v {
                    *x = words.next().context("short OFFSET")?.parse()?;
                }
                nodes[*stack.last().context("OFFSET outside a joint")?].translation = Vec3::from_array(v);
            }
            "CHANNELS" => {
                let n: usize = words.next().context("short CHANNELS")?.parse()?;
                let joint = *stack.last().context("CHANNELS outside a joint")?;
                for _ in 0..n {
                    channels.push((joint, words.next().context("short CHANNELS")?.to_ascii_lowercase()));
                }
            }
            "MOTION" => break,
            other => bail!("unexpected '{other}' in BVH"),
        }
    }
    ensure!(words.next().is_some_and(|w| w.eq_ignore_ascii_case("Frames:")), "BVH has no frame count");
    let frames: usize = words.next().context("missing frame count")?.parse()?;
    for label in ["Frame", "Time:"] {
        let w = words.next().unwrap_or("");
        ensure!(w.eq_ignore_ascii_case(label), "expected {label} in BVH, found '{w}'");
    }
    let step: f32 = words.next().context("missing frame time")?.parse()?;
    let data = words.map(|w| w.parse::<f32>()).collect::<std::result::Result<Vec<_>, _>>()?;
    ensure!(frames > 0 && !channels.is_empty() && data.len() / channels.len() >= frames, "BVH motion data is incomplete");

    let times: Vec<f32> = (0..frames).map(|i| i as f32 * step).collect();
    let mut moves: Vec<Option<Vec<Vec3>>> = vec![None; nodes.len()];
    let mut turns: Vec<Option<Vec<Quat>>> = vec![None; nodes.len()];
    for (joint, name) in &channels {
        if name.ends_with("position") {
            moves[*joint] = Some(vec![nodes[*joint].translation; frames]);
        } else {
            turns[*joint] = Some(vec![Quat::IDENTITY; frames]);
        }
    }
    for (frame, row) in data.chunks_exact(channels.len()).take(frames).enumerate() {
        for ((joint, name), &value) in channels.iter().zip(row) {
            let axis = match name.as_bytes()[0] {
                b'x' => 0,
                b'y' => 1,
                b'z' => 2,
                _ => bail!("unknown BVH channel {name}"),
            };
            if name.ends_with("position") {
                moves[*joint].as_mut().unwrap()[frame][axis] = value;
            } else {
                let q = &mut turns[*joint].as_mut().unwrap()[frame];
                *q = *q * Quat::from_axis_angle(Vec3::AXES[axis], value.to_radians());
            }
        }
    }
    for (node, (m, r)) in nodes.iter_mut().zip(moves.into_iter().zip(turns)) {
        node.moves = m.map(|values| Track { times: times.clone(), values });
        node.turns = r.map(|values| Track { times: times.clone(), values });
    }
    Ok((nodes, (frames - 1) as f32 * step))
}

fn gltf(path: &Path) -> Result<(Vec<Node>, f32)> {
    use gltf::animation::{util::ReadOutputs, Interpolation};
    let (doc, buffers, _) = gltf::import(path).with_context(|| format!("could not read {}", path.display()))?;
    let animation = doc.animations().next().context("this glTF file has no animation")?;

    // Depth first, so that parents come before children.
    let mut nodes = Vec::new();
    let mut place = vec![None; doc.nodes().len()];
    let is_child: std::collections::HashSet<usize> = doc.nodes().flat_map(|n| n.children().map(|c| c.index()).collect::<Vec<_>>()).collect();
    let mut stack: Vec<(gltf::Node, Option<usize>)> = doc.nodes().filter(|n| !is_child.contains(&n.index())).map(|n| (n, None)).collect();
    while let Some((node, parent)) = stack.pop() {
        let (t, r, s) = node.transform().decomposed();
        place[node.index()] = Some(nodes.len());
        nodes.push(Node {
            name: node.name().unwrap_or("").to_string(),
            parent,
            translation: Vec3::from_array(t),
            rotation: Quat::from_array(r),
            scale: Vec3::from_array(s),
            moves: None,
            turns: None,
        });
        let me = Some(nodes.len() - 1);
        for child in node.children() {
            stack.push((child, me));
        }
    }

    let mut duration = 0.0f32;
    for channel in animation.channels() {
        let Some(index) = place[channel.target().node().index()] else { continue };
        let reader = channel.reader(|b| buffers.get(b.index()).map(|d| &d.0[..]));
        let Some(inputs) = reader.read_inputs() else { continue };
        let times: Vec<f32> = inputs.collect();
        duration = duration.max(times.last().copied().unwrap_or(0.0));
        // Cubic splines store tangents either side of each value; keep the value.
        let (skip, every) = if channel.sampler().interpolation() == Interpolation::CubicSpline { (1, 3) } else { (0, 1) };
        match reader.read_outputs() {
            Some(ReadOutputs::Translations(v)) => {
                let values: Vec<Vec3> = v.map(Vec3::from_array).skip(skip).step_by(every).collect();
                if !times.is_empty() && values.len() >= times.len() {
                    nodes[index].moves = Some(Track { times, values });
                }
            }
            Some(ReadOutputs::Rotations(v)) => {
                let values: Vec<Quat> = v.into_f32().map(|q| Quat::from_array(q).normalize()).skip(skip).step_by(every).collect();
                if !times.is_empty() && values.len() >= times.len() {
                    nodes[index].turns = Some(Track { times, values });
                }
            }
            _ => {}
        }
    }
    Ok((nodes, duration))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bvh() {
        let text = "HIERARCHY\nROOT Hips\n{\nOFFSET 0 0 0\nCHANNELS 6 Xposition Yposition Zposition Zrotation Xrotation Yrotation\nJOINT LeftArm\n{\nOFFSET 1 2 0\nCHANNELS 3 Zrotation Xrotation Yrotation\nEnd Site\n{\nOFFSET 1 0 0\n}\n}\n}\nMOTION\nFrames: 2\nFrame Time: 0.5\n0 1 0 0 0 0 0 0 0\n0 3 0 0 0 90 0 0 0\n";
        let (nodes, duration) = bvh(text).unwrap();
        assert_eq!(nodes.len(), 3);
        assert_eq!(duration, 0.5);
        assert_eq!(nodes[2].parent, Some(1));
        assert_eq!(nodes[0].moves.as_ref().unwrap().at(0.25, |a, b, f| a.lerp(b, f)).y, 2.0);
    }

    #[test]
    fn mixamo_upper_arm_wins_over_collarbone() {
        let c = candidates(L_SHOULDER);
        let at = |n: &str| c.iter().position(|x| x == n).unwrap();
        assert!(at("leftarm") < at("leftshoulder"));
        assert_eq!(simplify("mixamorig:LeftUpLeg"), "leftupleg");
        assert_eq!(simplify("mixamorigLeftArm"), "leftarm");
    }
}
