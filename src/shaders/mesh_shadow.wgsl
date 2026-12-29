// Triangles as each lamp sees them. Every side of the cube around a lamp gets
// all of them, and keeps what lands on its own part of the texture.

@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var<uniform> object: Object;
@group(1) @binding(1) var<storage, read> posed: array<Posed>;
@group(1) @binding(2) var<storage, read> base: array<Base>;
@group(2) @binding(0) var colors: texture_2d<f32>;
@group(2) @binding(1) var relief: texture_2d<f32>;
@group(2) @binding(2) var smooth_repeat: sampler;

struct Varying {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) alpha: f32,
    @location(2) @interpolate(flat) side: vec2f,
};

@vertex
fn vertex(@builtin(vertex_index) id: u32, @builtin(instance_index) which: u32, @location(0) uv: vec2f) -> Varying {
    var v: Varying;
    v.clip = vec4f(0.0, 0.0, -1.0, 1.0);
    // Things that glow do not stand in their own light.
    if (unpack2x16float(base[id].b).y < 0.0) {
        return v;
    }
    let lamp = which / 6u;
    var side: Side;
    side.axis = which % 3u;
    let negative = (which % 6u) / 3u;
    side.sign = 1.0 - 2.0 * f32(negative);
    side.corner = vec2f(f32((lamp & 3u) * 3u + side.axis), f32((lamp >> 2u) * 2u + negative));

    let from_lamp = posed[id].position - mix(camera.lamps0[lamp].xyz, camera.lamps1[lamp].xyz, slice_of(object));
    let p = on_side(side, turned(from_lamp));
    let middle = (side.corner + 0.5) / SIDES * 2.0 - 1.0;
    v.clip = vec4f(middle.x * p.z + p.x / SIDES.x, -middle.y * p.z - p.y / SIDES.y, camera.lamp_info[lamp].x, p.z);
    v.uv = uv;
    v.alpha = posed[id].cov_a.w;
    v.side = side.corner;
    return v;
}

@fragment
fn fragment(v: Varying) {
    let alpha = textureSample(colors, smooth_repeat, v.uv).a * v.alpha;
    if (any(floor(v.clip.xy / SIDE) != v.side)) {
        discard;
    }
    if (random3(vec3u(vec2u(v.clip.xy), object.counts.z * 31u + object.counts.w + 7u)).x >= alpha) {
        discard;
    }
}
