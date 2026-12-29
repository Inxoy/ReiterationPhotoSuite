// Shared by everything that draws objects. Mirrors the structs in render/mod.rs.

struct Posed {
    position: vec3f,
    alpha_facing: u32,  // 16 bits of opacity, 2 x 8 of direction
    cov_a: vec4f,       // xx xy xz yy; for the corner of a mesh, which way it faces and opacity
    cov_b: vec2f,       // yz zz
    rg: u32,
    b_time: u32,        // blue, and this splat's place inside the time slice
};

struct Base {
    position: vec3f,
    alpha: f32,
    rotation: vec4f,
    scale: vec3f,       // no thickness (z) marks the corner of a mesh
    loose: f32,
    rg: u32,
    b: u32,
    bones: u32,
    weights: u32,
};

struct Flow {
    a: vec4f,           // kind, strength, scale, onset
    center: vec4f,      // xyz, radius
    axis: vec4f,        // xyz, extra
    b: vec4f,           // spread, reform, fade, loose only
};

struct Object {
    model0: mat4x4f,    // at the start and end of the time slice
    model1: mat4x4f,
    time: vec4f,        // slice start, slice end, exposure window, scene time at shutter opening
    bones: vec4f,       // track start, keys per second, key count, bones per key
    fx: vec4f,          // drag seconds, wind metres, gust rate, splat scale
    wind: vec4f,        // xyz direction
    look: vec4f,        // gain, opacity, highlight boost, power of glowing splats
    counts: vec4u,      // colour of the glow, flows, sample seed, id
    flows: array<Flow, 4>,
};

// Directions are folded onto an octahedron, then flattened into a square.
fn pack_alpha_facing(alpha: f32, direction: vec3f) -> u32 {
    let sum = abs(direction.x) + abs(direction.y) + abs(direction.z);
    var flat_direction = vec2f(0.0);
    if (sum > 1e-12) {
        let n = direction / sum;
        flat_direction = n.xy;
        if (n.z < 0.0) {
            flat_direction = (1.0 - abs(n.yx)) * select(vec2f(-1.0), vec2f(1.0), n.xy >= vec2f(0.0));
        }
    }
    let d = vec2u(round((clamp(flat_direction, vec2f(-1.0), vec2f(1.0)) * 0.5 + 0.5) * 255.0));
    return u32(round(clamp(alpha, 0.0, 1.0) * 65535.0)) | (d.x << 16u) | (d.y << 24u);
}

fn unpack_alpha(v: u32) -> f32 {
    return f32(v & 65535u) / 65535.0;
}

fn unpack_facing(v: u32) -> vec3f {
    let d = vec2f(f32((v >> 16u) & 255u), f32(v >> 24u)) / 255.0 * 2.0 - 1.0;
    var n = vec3f(d, 1.0 - abs(d.x) - abs(d.y));
    if (n.z < 0.0) {
        n = vec3f((1.0 - abs(n.yx)) * select(vec2f(-1.0), vec2f(1.0), n.xy >= vec2f(0.0)), n.z);
    }
    return normalize(n);
}

fn pcg3(v0: vec3u) -> vec3u {
    var v = v0 * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v = v ^ (v >> vec3u(16u));
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    return v;
}

fn random3(v: vec3u) -> vec3f {
    return vec3f(pcg3(v) >> vec3u(8u)) / 16777216.0;
}

// A mesh moves as one, or it would tear: its place in the time slice is
// drawn once for every instant.
fn slice_of(object: Object) -> f32 {
    return random3(vec3u(object.counts.w, 5u, object.counts.z)).x;
}
