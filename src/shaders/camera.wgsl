// Shared by splat.wgsl and shadow.wgsl. Mirrors CameraUniform in render/mod.rs.

struct Camera {
    m0: mat4x4f,        // world to clip at the start and end of the slice
    m1: mat4x4f,
    viewport: vec4f,    // width, height, ambient on/off, flash on/off
    eye: vec4f,         // xyz, room light
    // Lamps at the start and end of the slice: xyz, brightness at one metre.
    // The first one without brightness ends the list.
    lamps0: array<vec4f, 16>,
    lamps1: array<vec4f, 16>,
    lamp_tint: array<vec4f, 16>,
    lamp_info: array<vec4f, 16>,    // nearest thing that casts a shadow, casts any
    turn: vec4f,        // how the shadow cubes are turned, new for every instant
};

// Each lamp looks out through the six sides of a cube. All sides of all lamps
// share one texture: 4 x 4 lamps of 3 x 2 sides. Splats are drawn only on the
// side their middle is on; the cubes turn, so the seams average out.
const SIDE: f32 = 256.0;
const SIDES: vec2f = vec2f(12.0, 8.0);

struct Side {
    corner: vec2f,      // of its place in the texture, in sides
    axis: u32,
    sign: f32,
};

fn turned(v: vec3f) -> vec3f {
    let q = camera.turn;
    return v + 2.0 * cross(q.xyz, cross(q.xyz, v) + q.w * v);
}

fn side_of(lamp: u32, d: vec3f) -> Side {
    let a = abs(d);
    var axis = 0u;
    if (a.y > a.x) { axis = 1u; }
    if (a.z > a[axis]) { axis = 2u; }
    let negative = d[axis] < 0.0;
    var side: Side;
    side.axis = axis;
    side.sign = select(1.0, -1.0, negative);
    side.corner = vec2f(f32((lamp & 3u) * 3u + axis), f32((lamp >> 2u) * 2u + u32(negative)));
    return side;
}

// Across the side in -1..1 once divided by z, which is the depth.
fn on_side(side: Side, d: vec3f) -> vec3f {
    return vec3f(d[(side.axis + 1u) % 3u], d[(side.axis + 2u) % 3u], d[side.axis] * side.sign);
}
