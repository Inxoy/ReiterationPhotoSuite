// Light spreading sideways: halation inside the film, veil from the lens.

struct Scatter {
    a: vec4f,   // film w h, output w h
    b: vec4f,   // direction x y (in output texels, scaled by sigma), 1 / samples, unused
};

@group(0) @binding(0) var<uniform> scatter: Scatter;
@group(0) @binding(1) var output: texture_storage_2d<rgba16float, write>;
@group(0) @binding(2) var<storage, read> film: array<vec4f>;
@group(0) @binding(3) var source: texture_2d<f32>;
@group(0) @binding(4) var linear_clamp: sampler;

@compute @workgroup_size(8, 8)
fn shrink(@builtin(global_invocation_id) gid: vec3u) {
    let out_size = vec2u(scatter.a.zw);
    if (gid.x >= out_size.x || gid.y >= out_size.y) {
        return;
    }
    let size = vec2u(scatter.a.xy);
    var sum = vec3f(0.0);
    for (var y = 0u; y < 4u; y++) {
        for (var x = 0u; x < 4u; x++) {
            let q = min(gid.xy * 4u + vec2u(x, y), size - 1u);
            sum += film[q.y * size.x + q.x].rgb;
        }
    }
    textureStore(output, vec2i(gid.xy), vec4f(min(sum / 16.0 * scatter.b.z, vec3f(60000.0)), 1.0));
}

@compute @workgroup_size(8, 8)
fn blur(@builtin(global_invocation_id) gid: vec3u) {
    let out_size = vec2u(scatter.a.zw);
    if (gid.x >= out_size.x || gid.y >= out_size.y) {
        return;
    }
    let at = (vec2f(gid.xy) + 0.5) / scatter.a.zw;
    var sum = vec3f(0.0);
    var total = 0.0;
    // Taps stay about a texel and a half apart, or small lights would turn
    // into rows of dots in large pictures.
    let sigma = length(scatter.b.xy);
    let taps = clamp(i32(ceil(sigma * 2.0)), 4, 160);
    for (var i = -taps; i <= taps; i++) {
        let x = f32(i) * 3.0 / f32(taps);
        // Longer tail than a Gaussian, as real halos have.
        let w = exp(-0.5 * x * x) + 0.12 * exp(-abs(x));
        sum += textureSampleLevel(source, linear_clamp, at + scatter.b.xy * x / scatter.a.zw, 0.0).rgb * w;
        total += w;
    }
    textureStore(output, vec2i(gid.xy), vec4f(sum / total, 1.0));
}
