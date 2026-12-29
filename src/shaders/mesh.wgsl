// Draws triangles whose corners deform.wgsl has put in place. Light is worked
// out for every pixel. See-through parts are drawn by chance, like splats.

@group(1) @binding(0) var<uniform> object: Object;
@group(1) @binding(1) var<storage, read> posed: array<Posed>;
@group(1) @binding(2) var<storage, read> base: array<Base>;
@group(2) @binding(0) var colors: texture_2d<f32>;
@group(2) @binding(1) var relief: texture_2d<f32>;
@group(2) @binding(2) var smooth_repeat: sampler;

struct Varying {
    @builtin(position) clip: vec4f,
    @location(0) place: vec3f,
    @location(1) facing: vec3f,
    @location(2) uv: vec2f,
    @location(3) tint: vec4f,
    @location(4) even: f32,
    @location(5) distance: f32,
};

@vertex
fn vertex(@builtin(vertex_index) id: u32, @location(0) uv: vec2f) -> Varying {
    let s = posed[id];
    let slice = slice_of(object);
    let m = mat4x4f(
        mix(camera.m0[0], camera.m1[0], slice),
        mix(camera.m0[1], camera.m1[1], slice),
        mix(camera.m0[2], camera.m1[2], slice),
        mix(camera.m0[3], camera.m1[3], slice),
    );
    let b_even = unpack2x16float(base[id].b);
    var v: Varying;
    v.clip = m * vec4f(s.position, 1.0);
    v.place = s.position;
    v.facing = s.cov_a.xyz;
    v.uv = uv;
    v.tint = vec4f(unpack2x16float(s.rg), b_even.x, s.cov_a.w);
    v.even = b_even.y;
    v.distance = v.clip.w;
    return v;
}

// The same two lamps as in procedural.rs, but they stay where they are when
// the model turns.
fn studio_light(n: vec3f) -> f32 {
    let key = max(dot(n, normalize(vec3f(-0.55, 0.65, 0.52))), 0.0);
    let rim = max(dot(n, normalize(vec3f(0.8, 0.25, -0.55))), 0.0);
    return 0.05 + 0.10 * (n.y * 0.5 + 0.5) + 0.75 * key + 0.35 * rim;
}

@fragment
fn fragment(v: Varying) -> @location(0) vec4f {
    let px = dpdx(v.place);
    let py = dpdy(v.place);
    let tx = dpdx(v.uv);
    let ty = dpdy(v.uv);
    let paint = textureSample(colors, smooth_repeat, v.uv);
    let bump = textureSample(relief, smooth_repeat, v.uv).xyz * 2.0 - 1.0;

    let chance = random3(vec3u(vec2u(v.clip.xy), object.counts.z * 31u + object.counts.w)).x;
    if (chance >= paint.a * v.tint.a) {
        discard;
    }
    var color = paint.rgb * v.tint.rgb;
    let peak = max(color.x, max(color.y, color.z));
    color *= 1.0 + object.look.z * pow(min(peak, 1.0), 4.0);

    let to_eye = camera.eye.xyz - v.place;
    var light = camera.viewport.z * object.look.w * unpack4x8unorm(object.counts.x).rgb;
    if (v.even >= 0.0) {
        // Both sides can be seen. The flat triangle tells which one this is.
        var flat_normal = normalize(cross(px, py));
        flat_normal *= select(-1.0, 1.0, dot(flat_normal, to_eye) >= 0.0);
        var n = normalize(v.facing);
        let side = select(-1.0, 1.0, dot(n, flat_normal) >= 0.0);
        let turn = tx.x * ty.y - ty.x * tx.y;
        if (abs(turn) > 1e-20) {
            // Where the picture's right and up lie in space.
            let right = (px * ty.y - py * tx.y) * sign(turn);
            let up = (px * ty.x - py * tx.x) * sign(turn);
            let r = right - n * dot(right, n);
            let u = up - n * dot(up, n);
            n = normalize(r / max(length(r), 1e-12) * bump.x + u / max(length(u), 1e-12) * bump.y + n * max(bump.z, 0.2));
        }
        n *= side;

        let d2 = dot(to_eye, to_eye);
        let flash = camera.viewport.w * max(dot(n, to_eye), 0.0) / sqrt(max(d2, 1e-12)) / max(d2, 0.09);
        light = vec3f(camera.viewport.z * camera.eye.w * mix(studio_light(n), 1.0, min(v.even, 1.0)) + flash);
        if (v.even >= 2.0) {
            // Some sets come with their own pool of light.
            light = vec3f(camera.viewport.z * camera.eye.w * (v.even - 2.0) + flash);
        }
        if (camera.viewport.z > 0.0) {
            let slice = slice_of(object);
            for (var i = 0u; i < 16u; i++) {
                let lamp = mix(camera.lamps0[i], camera.lamps1[i], slice);
                if (lamp.w <= 0.0) {
                    break;
                }
                let to_lamp = lamp.xyz - v.place;
                let l2 = dot(to_lamp, to_lamp);
                let l = sqrt(max(l2, 1e-12));
                let slant = dot(n, to_lamp) / l;
                // Relief must not catch light that the surface itself turns away from.
                if (slant <= 0.0 || dot(flat_normal, to_lamp) <= 0.0) {
                    continue;
                }
                // Look from a texel above the surface, or it would shadow itself.
                if (reaches(i, flat_normal * (0.003 + 0.01 * l) - to_lamp)) {
                    light += camera.lamp_tint[i].rgb * lamp.w * slant / (l2 + 0.0025);
                }
            }
        }
        light *= object.look.x;
    }
    return vec4f(min(color * light, vec3f(60000.0)), min(v.distance, 60000.0));
}
