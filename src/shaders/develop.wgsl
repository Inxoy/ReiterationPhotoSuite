// The darkroom: exposure to negative, grain, negative to print.

struct Develop {
    spectral: vec4f,    // film response through the filter, exposure
    film: vec4f,        // density range, slope, offset, middle grey density
    paper: vec4f,       // black density, slope, middle grey position, edge burn
    grain: vec4f,       // granularity, clump mm, pixel mm, seed
    scatter: vec4f,     // halation, veil, samples
    size: vec4f,        // width, height, purity of colours or 0 for black and white
    shadow_tone: vec4f,
    light_tone: vec4f,
};

@group(0) @binding(0) var<uniform> develop: Develop;
@group(0) @binding(1) var<storage, read> film: array<vec4f>;
@group(0) @binding(2) var halation: texture_2d<f32>;
@group(0) @binding(3) var veil: texture_2d<f32>;
@group(0) @binding(4) var linear_clamp: sampler;

@vertex
fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

fn cell_random(cell: vec2i, seed: u32) -> vec3f {
    var v = vec3u(bitcast<vec2u>(cell), seed) * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v = v ^ (v >> vec3u(16u));
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    return vec3f(v >> vec3u(8u)) / 16777216.0;
}

// One soft clump at a random spot in every cell. Unit variance, isotropic.
fn clumps(p: vec2f, seed: u32) -> f32 {
    let cell = vec2i(floor(p));
    var sum = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let c = cell + vec2i(x, y);
            let r = cell_random(c, seed);
            let d = p - vec2f(c) - r.xy;
            sum += (r.z * 2.0 - 1.0) * exp(-dot(d, d) / 0.32);
        }
    }
    return sum * 1.7320508 / 0.709;
}

// How light a point on the print is, for the light one layer of film received.
fn print_of(exposure: f32, position: vec2f, seed: u32) -> f32 {
    let x = log(max(exposure, 1e-7) / 0.18) / 2.3025851;
    var density = develop.film.x / (1.0 + exp(clamp(develop.film.z - develop.film.y * x, -60.0, 60.0)));

    // Granularity follows the square root of density (Selwyn) and falls with
    // the area being looked at, so prints match at any resolution.
    let clump = max(develop.grain.y, develop.grain.z);
    let mm = position * develop.grain.z;
    let noise = 0.85 * clumps(mm / clump, seed) + 0.53 * clumps(mm / (clump * 2.3) + 19.7, seed + 101u);
    density += develop.grain.x * sqrt(max(density, 0.0) + 0.04) * (0.0425 / clump) * noise;

    let corner = (position / develop.size.xy - 0.5) * 2.0;
    let burn = develop.paper.w * dot(corner, corner) * 0.5;
    let print = develop.film.w - density + develop.paper.z + burn * 0.6;
    let black = develop.paper.x;
    let ink = black / (1.0 + exp(clamp(-develop.paper.y * print, -60.0, 60.0)));
    let floor_light = pow(10.0, -black);
    return clamp((pow(10.0, -ink) - floor_light) / (1.0 - floor_light), 0.0, 1.0);
}

@fragment
fn fragment(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let size = vec2u(develop.size.xy);
    let pixel = min(vec2u(position.xy), size - 1u);
    let uv = position.xy / develop.size.xy;
    var light = film[pixel.y * size.x + pixel.x].rgb / develop.scatter.z;
    let spread = develop.scatter.xy;
    let purity = develop.size.z;
    // Light thrown back by the film base has passed the upper layers of colour
    // film, so it is mostly red.
    let halo = select(vec3f(1.0), vec3f(1.9, 0.8, 0.3), purity > 0.0);
    light = light * (1.0 - spread.x - spread.y)
        + textureSampleLevel(halation, linear_clamp, uv, 0.0).rgb * halo * spread.x
        + textureSampleLevel(veil, linear_clamp, uv, 0.0).rgb * spread.y;

    let seed = u32(develop.grain.w);
    var print = vec3f(0.0);
    if (purity > 0.0) {
        light *= develop.spectral.rgb * develop.spectral.w;
        // Purer colours keep their brightness.
        let grey = dot(light, vec3f(0.2126, 0.7152, 0.0722));
        light = max(mix(vec3f(grey), light, purity), vec3f(0.0));
        // Very strong light reaches the other layers too, and turns white.
        let peak = max(light.r, max(light.g, light.b));
        light += 0.04 * peak * peak / (peak + 4.0);
        for (var c = 0; c < 3; c++) {
            print[c] = print_of(light[c], position.xy, seed + 1000u * u32(c));
        }
    } else {
        print = vec3f(print_of(dot(light, develop.spectral.rgb) * develop.spectral.w, position.xy, seed));
    }

    let tone = mix(develop.shadow_tone.rgb, develop.light_tone.rgb, sqrt(print));
    return vec4f(clamp(print * tone, vec3f(0.0), vec3f(1.0)), 1.0);
}
