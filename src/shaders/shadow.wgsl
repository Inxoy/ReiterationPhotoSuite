// What each lamp can see, as depth. Like the picture itself, one map is coarse
// and grainy, and the sum over all instants is smooth.

@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var<uniform> object: Object;
@group(1) @binding(1) var<storage, read> posed: array<Posed>;
@group(1) @binding(2) var<storage, read> base: array<Base>;

struct Varying {
    @builtin(position) clip: vec4f,
    @location(0) corner: vec2f,
    @location(1) @interpolate(flat) side: vec2f,
    @location(2) @interpolate(flat) alpha: f32,
    @location(3) @interpolate(flat) id: u32,
};

const EXTENT: f32 = 2.5;

@vertex
fn vertex(@builtin(vertex_index) vi: u32, @builtin(instance_index) id: u32) -> Varying {
    var v: Varying;
    v.clip = vec4f(0.0, 0.0, -1.0, 1.0);
    let s = posed[id];
    let alpha = unpack_alpha(s.alpha_facing);
    // Things that glow do not stand in their own light.
    if (alpha < 0.003 || unpack2x16float(base[id].b).y < 0.0) {
        return v;
    }
    let lamp = vi >> 2u;
    let slice = unpack2x16float(s.b_time).y;
    let to_splat = s.position - mix(camera.lamps0[lamp].xyz, camera.lamps1[lamp].xyz, slice);
    let near = camera.lamp_info[lamp].x;

    let cov = mat3x3f(
        vec3f(s.cov_a.x, s.cov_a.y, s.cov_a.z),
        vec3f(s.cov_a.y, s.cov_a.w, s.cov_b.x),
        vec3f(s.cov_a.z, s.cov_b.x, s.cov_b.y),
    );
    // A real disc in space, so that surfaces get their true depth when the
    // light comes in low. Round splats turn to face the lamp.
    var n = unpack_facing(s.alpha_facing);
    if (dot(n, cov * n) * 6.0 > cov[0].x + cov[1].y + cov[2].z) {
        n = normalize(to_splat + vec3f(0.0, 1e-6, 0.0));
    }
    let t = normalize(cross(n, select(vec3f(1.0, 0.0, 0.0), vec3f(0.0, 1.0, 0.0), abs(n.x) > 0.7)));
    let b = cross(n, t);
    let xx = dot(t, cov * t);
    let xy = dot(t, cov * b);
    let yy = dot(b, cov * b);
    let mean = 0.5 * (xx + yy);
    let diff = 0.5 * (xx - yy);
    let root = sqrt(diff * diff + xy * xy);
    var angle = 0.0;
    if (root > 1e-6 * mean) {
        angle = 0.5 * atan2(xy, diff);
    }

    let d = turned(to_splat);
    let side = side_of(lamp, d);
    // Not thinner than a texel, or small splats would slip between them.
    let least = abs(d[side.axis]) / SIDE * 0.7;
    let major = max(sqrt(max(mean + root, 0.0)), least);
    let minor = max(sqrt(max(mean - root, 0.0)), least);
    let corner = (vec2f(f32(vi & 1u), f32((vi >> 1u) & 1u)) * 2.0 - 1.0) * EXTENT;
    let along = t * cos(angle) + b * sin(angle);
    let across = b * cos(angle) - t * sin(angle);
    let p = on_side(side, turned(to_splat + along * major * corner.x + across * minor * corner.y));

    // From the side's own -1..1 to its place in the texture.
    let middle = (side.corner + 0.5) / SIDES * 2.0 - 1.0;
    v.clip = vec4f(middle.x * p.z + p.x / SIDES.x, -middle.y * p.z - p.y / SIDES.y, near, p.z);
    v.corner = corner;
    v.side = side.corner;
    v.alpha = alpha;
    v.id = id;
    return v;
}

@fragment
fn fragment(v: Varying) {
    if (any(floor(v.clip.xy / SIDE) != v.side)) {
        discard;
    }
    let r2 = dot(v.corner, v.corner);
    let pixel = vec2u(v.clip.xy);
    let chance = random3(vec3u(pixel.x + (pixel.y << 14u), v.id, object.counts.z * 31u + object.counts.w + 7u)).x;
    if (r2 > EXTENT * EXTENT || chance >= v.alpha * exp(-0.5 * r2)) {
        discard;
    }
}
