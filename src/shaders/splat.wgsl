// Draws posed splats with stochastic transparency: each fragment is kept with
// a probability equal to its opacity and writes depth. Averaged over the many
// instants of an exposure this converges on exact, order-correct blending, so
// nothing ever needs sorting and moving subjects may interpenetrate freely.

@group(0) @binding(0) var<uniform> camera: Camera;
@group(0) @binding(1) var shadows: texture_depth_2d;
@group(1) @binding(0) var<uniform> object: Object;
@group(1) @binding(1) var<storage, read> posed: array<Posed>;
@group(1) @binding(2) var<storage, read> base: array<Base>;

struct Varying {
    @builtin(position) clip: vec4f,
    @location(0) corner: vec2f,
    @location(1) @interpolate(flat) light: vec4f,   // rgb, distance
    @location(2) @interpolate(flat) alpha: f32,
    @location(3) @interpolate(flat) id: u32,
};

const EXTENT: f32 = 3.0;

fn nowhere() -> Varying {
    var v: Varying;
    v.clip = vec4f(0.0, 0.0, -1.0, 1.0);
    v.corner = vec2f(0.0);
    v.light = vec4f(0.0);
    v.alpha = 0.0;
    v.id = 0u;
    return v;
}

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

// Light arriving from the lamps.
fn lamplight(p: vec3f, facing: vec3f, cov: mat3x3f, slice: f32) -> f32 {
    // Which side is the outside is unknown for captures, but a side that can
    // be seen is one that faces the camera.
    let n = select(-facing, facing, dot(facing, camera.eye.xyz - p) >= 0.0);
    // Round splats have no surface; they take light from all around.
    let plate = clamp(1.0 - 3.0 * dot(n, cov * n) / max(cov[0].x + cov[1].y + cov[2].z, 1e-20), 0.0, 1.0);
    // Look from just above the surface, or it would shadow itself.
    let above = p + n * min(1.5 * sqrt(0.5 * (cov[0].x + cov[1].y + cov[2].z)), 0.1);
    var sum = 0.0;
    for (var i = 0u; i < 16u; i++) {
        let lamp = mix(camera.lamps0[i], camera.lamps1[i], slice);
        if (lamp.w <= 0.0) {
            break;
        }
        let to_lamp = lamp.xyz - p;
        let d2 = dot(to_lamp, to_lamp);
        let slant = max(dot(n, to_lamp) / sqrt(max(d2, 1e-12)), 0.0);
        if (slant * plate + 1.0 - plate <= 0.0 || !reaches(i, above - lamp.xyz)) {
            continue;
        }
        // The added 5 cm squared keeps the lamp's own fittings from burning out.
        sum += lamp.w * mix(0.25, slant, plate) / (d2 + 0.0025);
    }
    return sum;
}

@vertex
fn vertex(@builtin(vertex_index) vi: u32, @builtin(instance_index) id: u32) -> Varying {
    let s = posed[id];
    let b_time = unpack2x16float(s.b_time);
    let alpha = unpack_alpha(s.alpha_facing);
    let m = mat4x4f(
        mix(camera.m0[0], camera.m1[0], b_time.y),
        mix(camera.m0[1], camera.m1[1], b_time.y),
        mix(camera.m0[2], camera.m1[2], b_time.y),
        mix(camera.m0[3], camera.m1[3], b_time.y),
    );
    let c = m * vec4f(s.position, 1.0);
    if (c.w < 0.03 || alpha < 0.003) {
        return nowhere();
    }
    let ndc = c.xy / c.w;

    // Project the covariance through the derivative of the whole camera.
    let row_w = vec3f(m[0].w, m[1].w, m[2].w);
    let jx = (vec3f(m[0].x, m[1].x, m[2].x) - ndc.x * row_w) / c.w;
    let jy = (vec3f(m[0].y, m[1].y, m[2].y) - ndc.y * row_w) / c.w;
    let cov = mat3x3f(
        vec3f(s.cov_a.x, s.cov_a.y, s.cov_a.z),
        vec3f(s.cov_a.y, s.cov_a.w, s.cov_b.x),
        vec3f(s.cov_a.z, s.cov_b.x, s.cov_b.y),
    );
    let half_size = camera.viewport.xy * 0.5;
    let cx = cov * jx;
    let cy = cov * jy;
    let xx = dot(jx, cx) * half_size.x * half_size.x;
    let xy = dot(jx, cy) * half_size.x * half_size.y;
    let yy = dot(jy, cy) * half_size.y * half_size.y;

    let mean = 0.5 * (xx + yy);
    let diff = 0.5 * (xx - yy);
    let root = sqrt(diff * diff + xy * xy);
    let major = min(sqrt(max(mean + root, 1e-8)), 1024.0);
    let minor = min(sqrt(max(mean - root, 1e-8)), 1024.0);
    var axis = vec2f(1.0, 0.0);
    if (root > 1e-9) {
        let angle = 0.5 * atan2(xy, diff);
        axis = vec2f(cos(angle), sin(angle));
    }

    let corner = vec2f(f32(vi & 1u), f32(vi >> 1u)) * 2.0 - 1.0;
    let offset = (axis * major * corner.x + vec2f(-axis.y, axis.x) * minor * corner.y) * EXTENT;

    var color = vec3f(unpack2x16float(s.rg), b_time.x);
    let peak = max(color.x, max(color.y, color.z));
    // Captures clip bright lamps to white; this gives them back their power.
    color *= 1.0 + object.look.z * pow(min(peak, 1.0), 4.0);
    let shade = unpack2x16float(base[id].b).y;
    var light = camera.viewport.z * object.look.w;
    if (shade >= 0.0) {
        let to_eye = s.position - camera.eye.xyz;
        light = camera.viewport.z * camera.eye.w + camera.viewport.w / max(dot(to_eye, to_eye), 0.09);
        if (camera.viewport.z > 0.0) {
            // Lamps light the bare surface, without the light baked into it.
            light += lamplight(s.position, unpack_facing(s.alpha_facing), cov, b_time.y) / max(shade, 0.02);
        }
        light *= object.look.x;
    }

    var v: Varying;
    v.clip = vec4f(ndc + offset / half_size, c.z / c.w, 1.0);
    v.corner = corner * EXTENT;
    v.light = vec4f(min(color * light, vec3f(60000.0)), min(c.w, 60000.0));
    v.alpha = alpha;
    v.id = id;
    return v;
}

@fragment
fn fragment(v: Varying) -> @location(0) vec4f {
    let r2 = dot(v.corner, v.corner);
    if (r2 > EXTENT * EXTENT) {
        discard;
    }
    let keep = v.alpha * exp(-0.5 * r2);
    let pixel = vec2u(v.clip.xy);
    if (random3(vec3u(pixel.x + (pixel.y << 14u), v.id, object.counts.z * 31u + object.counts.w)).x >= keep) {
        discard;
    }
    return v.light;
}
