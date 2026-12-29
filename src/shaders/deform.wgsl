// Puts every splat, and every corner of a mesh, where it is at one instant of the exposure.

struct BoneMatrix {
    r0: vec4f,
    r1: vec4f,
    r2: vec4f,
};

@group(0) @binding(0) var<uniform> object: Object;
@group(0) @binding(1) var<storage, read> base: array<Base>;
@group(0) @binding(2) var<storage, read_write> posed: array<Posed>;
@group(0) @binding(3) var<storage, read> track: array<BoneMatrix>;

fn quat_matrix(q: vec4f) -> mat3x3f {
    let x2 = q.x + q.x;
    let y2 = q.y + q.y;
    let z2 = q.z + q.z;
    return mat3x3f(
        vec3f(1.0 - q.y * y2 - q.z * z2, q.x * y2 + q.w * z2, q.x * z2 - q.w * y2),
        vec3f(q.x * y2 - q.w * z2, 1.0 - q.x * x2 - q.z * z2, q.y * z2 + q.w * x2),
        vec3f(q.x * z2 + q.w * y2, q.y * z2 - q.w * x2, 1.0 - q.x * x2 - q.y * y2),
    );
}

fn axis_rotation(axis: vec3f, angle: f32) -> mat3x3f {
    let h = angle * 0.5;
    return quat_matrix(vec4f(axis * sin(h), cos(h)));
}

// Arnold-Beltrami-Childress flow in two octaves: exactly divergence-free, so
// smoke neither bunches up nor thins out, and far cheaper than curl noise.
fn abc(p: vec3f, drift: f32) -> vec3f {
    let q = p + vec3f(0.31, 0.17, 0.23) * drift;
    let big = vec3f(sin(q.z) + 0.8 * cos(q.y), 0.9 * sin(q.x) + cos(q.z), 0.8 * sin(q.y) + 0.9 * cos(q.x));
    // Turned copy, so the octaves do not line up.
    let r = vec3f(0.8 * q.x + 0.6 * q.z, q.y, 0.8 * q.z - 0.6 * q.x) * 2.3 + vec3f(1.7, 4.1, 2.9) - vec3f(0.0, drift, 0.0);
    let s = vec3f(sin(r.z) + cos(r.y), sin(r.x) + cos(r.z), sin(r.y) + cos(r.x));
    let small = vec3f(0.8 * s.x - 0.6 * s.z, s.y, 0.6 * s.x + 0.8 * s.z);
    return big + 0.45 * small;
}

@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3u) {
    let id = gid.x;
    if (id >= arrayLength(&base)) {
        return;
    }
    let s = base[id];
    // Splats are spread over the time slice, which dissolves the stepping
    // between one sampled instant and the next.
    var slice = random3(vec3u(id, object.counts.w, object.counts.z)).x;
    var own = random3(vec3u(id, object.counts.w, 77u));
    let is_corner = s.scale.z <= 0.0;
    if (is_corner) {
        slice = slice_of(object);
        own = vec3f(0.5);
    }
    let t = mix(object.time.x, object.time.y, slice);

    var place = mat4x4f(
        mix(object.model0[0], object.model1[0], slice),
        mix(object.model0[1], object.model1[1], slice),
        mix(object.model0[2], object.model1[2], slice),
        mix(object.model0[3], object.model1[3], slice),
    );
    var local = vec4f(s.position, 1.0);
    var shape = quat_matrix(s.rotation);

    if (object.bones.z > 0.5) {
        // Loose splats are where their bone was a moment ago.
        let when = t - object.fx.x * s.loose;
        let key = clamp((when - object.bones.x) * object.bones.y, 0.0, object.bones.z - 1.0);
        let k0 = u32(min(floor(key), max(object.bones.z - 2.0, 0.0)));
        let blend = key - f32(k0);
        let per_key = u32(object.bones.w);
        let weights = unpack4x8unorm(s.weights);
        var r0 = vec4f(0.0);
        var r1 = vec4f(0.0);
        var r2 = vec4f(0.0);
        for (var i = 0u; i < 4u; i++) {
            let w = weights[i];
            if (w > 0.0) {
                let bone = (s.bones >> (8u * i)) & 255u;
                let a = track[k0 * per_key + bone];
                let b = track[(k0 + 1u) * per_key + bone];
                r0 += w * mix(a.r0, b.r0, blend);
                r1 += w * mix(a.r1, b.r1, blend);
                r2 += w * mix(a.r2, b.r2, blend);
            }
        }
        local = vec4f(dot(r0, local), dot(r1, local), dot(r2, local), 1.0);
        let turn = transpose(mat3x3f(r0.xyz, r1.xyz, r2.xyz));
        shape = turn * shape;
    }

    var p = (place * local).xyz;
    shape = mat3x3f(place[0].xyz, place[1].xyz, place[2].xyz) * shape;
    let size = select(s.scale * object.fx.w, vec3f(1.0), is_corner);
    var spread = mat3x3f(shape[0] * size.x, shape[1] * size.y, shape[2] * size.z);
    var alpha = s.alpha * object.look.y;

    if (object.fx.y > 0.0 && s.loose > 0.0) {
        let clock = (object.time.w + t) * object.fx.z * 6.2831853;
        let gust = 0.6 + 0.4 * sin(clock - dot(p, object.wind.xyz) * 2.0);
        let flutter = abc(p * 5.0 - object.wind.xyz * clock, clock) * 0.22;
        p += (object.wind.xyz * gust + flutter) * object.fx.y * s.loose;
    }

    let window = max(object.time.z, 1e-6);
    for (var i = 0u; i < min(object.counts.y, 4u); i++) {
        let f = object.flows[i];
        let kind = u32(f.a.x);
        let strength = f.a.y;
        let extra = f.axis.w;
        let axis = f.axis.xyz;
        let release = (f.a.w + own.x * f.b.x) * window;
        var age = max(t - release, 0.0);
        if (f.b.y > 0.5) {
            // Turn back halfway, to arrive home as the shutter closes.
            age = min(age, max(window - t, 0.0));
        }
        let from_center = p - f.center.xyz;
        var reach = 1.0;
        if (f.center.w > 0.0) {
            let d = from_center / f.center.w;
            reach = exp(-dot(d, d));
        }
        reach *= mix(1.0, s.loose, f.b.w);
        if (reach < 0.001) {
            continue;
        }

        switch kind {
            case 1u: {
                let steps = 6;
                let dt = age / f32(steps);
                for (var k = 0; k < steps; k++) {
                    p += abc(p * f.a.z, f32(k) * dt * extra * 6.0) * strength * 0.5 * reach * dt;
                }
            }
            case 2u: {
                let along = axis * dot(from_center, axis);
                let out = from_center - along;
                let speed = strength / (1.0 + dot(out, out) * f.a.z);
                let turn = axis_rotation(axis, speed * age * reach);
                p = f.center.xyz + along + turn * out + axis * extra * age * reach * (0.4 + own.y);
                spread = turn * spread;
            }
            case 3u: {
                let turn = axis_rotation(axis, extra * age * reach);
                let shrink = exp(-strength * age * reach * (0.6 + 0.8 * own.y));
                p = f.center.xyz + turn * from_center * shrink;
                spread = turn * spread * max(shrink, 0.15);
            }
            case 4u: {
                p += (axis * strength * (0.5 + own.y) + abc(p * f.a.z, age) * extra * 0.5) * age * reach;
            }
            case 5u: {
                let away = normalize(from_center + (own - 0.5) * 0.5 + vec3f(1e-4));
                p += away * strength * (0.3 + own.y) * age * reach;
                p.y -= 0.5 * extra * age * age * reach;
            }
            case 6u: {
                // Runs all the time; onset fades it in.
                let grow = min(age * 4.0, 1.0);
                p += axis * strength * reach * grow * sin(dot(p, vec3f(0.7, 1.0, 0.5)) * f.a.z * 6.2831853 - t * extra * 6.2831853);
            }
            default: {}
        }
        alpha *= exp(-f.b.z * age * reach);
    }

    if (is_corner) {
        var corner: Posed;
        corner.position = p;
        corner.cov_a = vec4f(spread[2] / max(length(spread[2]), 1e-12), alpha);
        corner.rg = s.rg;
        posed[id] = corner;
        return;
    }

    // The thinnest direction of a splat is the way its surface faces.
    var thin = 0;
    if (s.scale.y < s.scale[thin]) { thin = 1; }
    if (s.scale.z < s.scale[thin]) { thin = 2; }

    // Covariance = spread * transpose(spread)
    let a = spread[0];
    let b = spread[1];
    let c = spread[2];
    var result: Posed;
    result.position = p;
    result.alpha_facing = pack_alpha_facing(alpha, spread[thin]);
    result.cov_a = vec4f(
        a.x * a.x + b.x * b.x + c.x * c.x,
        a.x * a.y + b.x * b.y + c.x * c.y,
        a.x * a.z + b.x * b.z + c.x * c.z,
        a.y * a.y + b.y * b.y + c.y * c.y,
    );
    result.cov_b = vec2f(
        a.y * a.z + b.y * b.z + c.y * c.z,
        a.z * a.z + b.z * b.z + c.z * c.z,
    );
    result.rg = s.rg;
    result.b_time = pack2x16float(vec2f(unpack2x16float(s.b).x, slice));
    posed[id] = result;
}
