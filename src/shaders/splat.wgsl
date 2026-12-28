// Draws posed splats with stochastic transparency: each fragment is kept with
// a probability equal to its opacity and writes depth. Averaged over the many
// instants of an exposure this converges on exact, order-correct blending, so
// nothing ever needs sorting and moving subjects may interpenetrate freely.

struct Camera {
    m0: mat4x4f,        // world to clip at the start and end of the slice
    m1: mat4x4f,
    viewport: vec4f,    // width, height, ambient on/off, flash on/off
    eye: vec4f,
};

@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var<uniform> object: Object;
@group(1) @binding(1) var<storage, read> posed: array<Posed>;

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

@vertex
fn vertex(@builtin(vertex_index) vi: u32, @builtin(instance_index) id: u32) -> Varying {
    let s = posed[id];
    let b_time = unpack2x16float(s.b_time);
    let m = mat4x4f(
        mix(camera.m0[0], camera.m1[0], b_time.y),
        mix(camera.m0[1], camera.m1[1], b_time.y),
        mix(camera.m0[2], camera.m1[2], b_time.y),
        mix(camera.m0[3], camera.m1[3], b_time.y),
    );
    let c = m * vec4f(s.position, 1.0);
    if (c.w < 0.03 || s.alpha < 0.003) {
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
    var light = camera.viewport.z;
    if (object.look.w < 0.5) {
        let to_eye = s.position - camera.eye.xyz;
        light += camera.viewport.w / max(dot(to_eye, to_eye), 0.09);
    }

    var v: Varying;
    v.clip = vec4f(ndc + offset / half_size, c.z / c.w, 1.0);
    v.corner = corner * EXTENT;
    v.light = vec4f(min(color * object.look.x * light, vec3f(60000.0)), min(c.w, 60000.0));
    v.alpha = min(s.alpha, 1.0);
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
