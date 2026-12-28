// Shared by deform.wgsl and splat.wgsl. Mirrors the structs in render/mod.rs.

struct Posed {
    position: vec3f,
    alpha: f32,
    cov_a: vec4f,       // xx xy xz yy
    cov_b: vec2f,       // yz zz
    rg: u32,
    b_time: u32,        // blue, and this splat's place inside the time slice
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
    look: vec4f,        // gain, opacity, highlight boost, is a light source
    counts: vec4u,      // splats, flows, sample seed, id
    flows: array<Flow, 4>,
};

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
