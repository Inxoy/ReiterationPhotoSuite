// Adds one instant to the film: lens aberrations, vignetting and the shutter
// are all evaluated here, for the single path through the pupil it was
// rendered with.

struct Lens {
    size: vec4f,        // film pixels w h, rendered pixels w h
    gate: vec4f,        // half gate mm x y, lens shift mm x y
    pupil: vec4f,       // position in the fully open pupil, pupil limit, barrel
    seidel: vec4f,      // spherical, coma, astigmatism, field curvature (mm)
    shape: vec4f,       // distortion, chromatic, circle radius mm, image distance mm
    shutter: vec4f,     // slice start, slice end, open time, curtain travel
    misc: vec4f,        // weight, curtain runs across x, overscan, clear first
};

@group(0) @binding(0) var<uniform> lens: Lens;
@group(0) @binding(1) var<storage, read_write> film: array<vec4f>;
@group(0) @binding(2) var instant: texture_2d<f32>;
@group(0) @binding(3) var linear_clamp: sampler;

fn shutter_open(across: f32) -> f32 {
    // This row is uncovered from `opens` for `shutter.z` seconds.
    let opens = across * lens.shutter.w;
    let closes = opens + lens.shutter.z;
    let slice = lens.shutter.y - lens.shutter.x;
    if (slice < 1e-9) {
        return select(0.0, 1.0, lens.shutter.x >= opens && lens.shutter.x <= closes);
    }
    let overlap = min(lens.shutter.y, closes) - max(lens.shutter.x, opens);
    return clamp(overlap / slice, 0.0, 1.0);
}

fn lookup(mm: vec2f) -> vec3f {
    let ndc = (mm - lens.gate.zw) / (lens.gate.xy * lens.misc.z);
    let uv = vec2f(ndc.x, -ndc.y) * 0.5 + 0.5;
    return textureSampleLevel(instant, linear_clamp, uv, 0.0).rgb;
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3u) {
    let size = vec2u(lens.size.xy);
    if (gid.x >= size.x || gid.y >= size.y) {
        return;
    }
    let index = gid.y * size.x + gid.x;
    let uv = (vec2f(gid.xy) + 0.5) / lens.size.xy;
    // Millimetres from the axis of the lens.
    let mm = vec2f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0) * lens.gate.xy + lens.gate.zw;
    let radius = length(mm);
    let h = radius / lens.shape.z;
    var outward = vec2f(1.0, 0.0);
    if (radius > 1e-5) {
        outward = mm / radius;
    }

    // Light lost on the way: the barrel clips the pupil, the cosine law dims
    // the edges, and nothing arrives outside the image circle.
    let clipped = length(lens.pupil.xy + outward * h * lens.pupil.w);
    var weight = 1.0 - smoothstep(lens.pupil.z * 0.98, lens.pupil.z * 1.02, clipped);
    let cos2 = 1.0 / (1.0 + radius * radius / (lens.shape.w * lens.shape.w));
    weight *= cos2 * cos2;
    weight *= 1.0 - smoothstep(1.0, 1.06, h);
    weight *= shutter_open(select(uv.y, uv.x, lens.misc.y > 0.5));
    weight *= lens.misc.x;

    var light = vec3f(0.0);
    if (weight > 0.0) {
        // Third-order aberrations, resolved along and across the field.
        let across = vec2f(-outward.y, outward.x);
        let px = dot(lens.pupil.xy, outward);
        let py = dot(lens.pupil.xy, across);
        let r2 = px * px + py * py;
        let along_error = lens.seidel.x * r2 * px
            + lens.seidel.y * h * (3.0 * px * px + py * py) / 3.0
            + (lens.seidel.z + lens.seidel.w) * h * h * px;
        let across_error = lens.seidel.x * r2 * py
            + lens.seidel.y * h * 2.0 * px * py / 3.0
            + lens.seidel.w * h * h * py;
        let ideal = mm * (1.0 + lens.shape.x * h * h) - outward * along_error - across * across_error;
        if (lens.shape.y > 0.0) {
            light = vec3f(
                lookup(ideal * (1.0 + lens.shape.y)).r,
                lookup(ideal).g,
                lookup(ideal * (1.0 - lens.shape.y)).b,
            );
        } else {
            light = lookup(ideal);
        }
    }
    let added = vec4f(light * weight, 1.0);
    if (lens.misc.w > 0.5) {
        film[index] = added;
    } else {
        film[index] += added;
    }
}
