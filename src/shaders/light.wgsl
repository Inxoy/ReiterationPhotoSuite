// Lamps and their shadows. Shared by splat.wgsl and mesh.wgsl.

@group(0) @binding(0) var<uniform> camera: Camera;
@group(0) @binding(1) var shadows: texture_depth_2d;

// Can the lamp see this point?
fn reaches(lamp: u32, from_lamp: vec3f) -> bool {
    let info = camera.lamp_info[lamp];
    if (info.y < 0.5) {
        return true;
    }
    let d = turned(from_lamp);
    let side = side_of(lamp, d);
    let p = on_side(side, d);
    let at = side.corner + clamp(p.xy / max(p.z, 1e-6) * 0.5 + 0.5, vec2f(0.0), vec2f(0.9999));
    let depth = textureLoad(shadows, vec2i(at * SIDE), 0);
    // Reversed depth: nearer is larger, nothing there is zero.
    let slack = 0.008 + p.z * 0.006;
    return depth * max(p.z - slack, info.x) <= info.x;
}
