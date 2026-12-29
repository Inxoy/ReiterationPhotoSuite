// Follows every particle of a fluid from its birth to this instant. Nothing is
// remembered between instants, so they can be asked for in any order.

@group(0) @binding(0) var<uniform> object: Object;
@group(0) @binding(1) var<storage, read> base: array<Base>;
@group(0) @binding(2) var<storage, read_write> posed: array<Posed>;
// Where the opening was over time, three rows a key, then distances to the
// nearest surface, four in each.
@group(0) @binding(3) var<storage, read> table: array<vec4f>;

const WATER: u32 = 0u;
const SMOKE: u32 = 1u;
const FIRE: u32 = 2u;
const RIVER: u32 = 3u;

fn abc(p: vec3f, drift: f32) -> vec3f {
    let q = p + vec3f(0.31, 0.17, 0.23) * drift;
    let big = vec3f(sin(q.z) + 0.8 * cos(q.y), 0.9 * sin(q.x) + cos(q.z), 0.8 * sin(q.y) + 0.9 * cos(q.x));
    let r = vec3f(0.8 * q.x + 0.6 * q.z, q.y, 0.8 * q.z - 0.6 * q.x) * 2.3 + vec3f(1.7, 4.1, 2.9) - vec3f(0.0, drift, 0.0);
    let s = vec3f(sin(r.z) + cos(r.y), sin(r.x) + cos(r.z), sin(r.y) + cos(r.x));
    return big + 0.45 * vec3f(0.8 * s.x - 0.6 * s.z, s.y, 0.6 * s.x + 0.8 * s.z);
}

// Eddies of every size, the small ones weaker and quicker.
fn eddies(p: vec3f, drift: f32) -> vec3f {
    let q = p * 2.9 + vec3f(3.1, 1.3, 5.7);
    return 0.62 * abc(p, drift) + 0.42 * abc(vec3f(q.z, q.x, q.y), drift * 1.8) + 0.24 * abc(q.yzx * 2.6, drift * 3.0);
}

// Smooth and random along a line, 0..1.
fn puffs(x: f32, seed: u32) -> f32 {
    let i = floor(x);
    let f = x - i;
    let a = random3(vec3u(u32(i32(i) + 1000000), seed, 5u)).x;
    let b = random3(vec3u(u32(i32(i) + 1000001), seed, 5u)).x;
    return mix(a, b, f * f * (3.0 - 2.0 * f));
}

fn opening(t: f32) -> mat4x4f {
    let key = clamp((t - object.bones.x) * object.bones.y, 0.0, object.bones.z - 1.0);
    let k = u32(min(floor(key), max(object.bones.z - 2.0, 0.0)));
    let f = key - f32(k);
    let r0 = mix(table[k * 3u], table[k * 3u + 3u], f);
    let r1 = mix(table[k * 3u + 1u], table[k * 3u + 4u], f);
    let r2 = mix(table[k * 3u + 2u], table[k * 3u + 5u], f);
    return transpose(mat4x4f(r0, r1, r2, vec4f(0.0, 0.0, 0.0, 1.0)));
}

fn cell_distance(c: vec3u) -> f32 {
    let n = vec3u(object.flows[1].center.xyz);
    let i = c.x + n.x * (c.y + n.y * c.z);
    return table[u32(object.flows[1].center.w) + (i >> 2u)][i & 3u];
}

// Distance to the nearest surface, with the way out of it in xyz.
fn surface(p: vec3f) -> vec4f {
    let n = object.flows[1].center.xyz;
    let far = vec4f(0.0, 1.0, 0.0, 1e3);
    if (n.x < 2.0) {
        return far;
    }
    let g = (p - object.flows[1].a.xyz) / object.flows[1].a.w;
    if (any(g < vec3f(0.0)) || any(g >= n - 1.0)) {
        return far;
    }
    let c = vec3u(floor(g));
    let f = g - floor(g);
    let d000 = cell_distance(c);
    let d100 = cell_distance(c + vec3u(1u, 0u, 0u));
    let d010 = cell_distance(c + vec3u(0u, 1u, 0u));
    let d110 = cell_distance(c + vec3u(1u, 1u, 0u));
    let d001 = cell_distance(c + vec3u(0u, 0u, 1u));
    let d101 = cell_distance(c + vec3u(1u, 0u, 1u));
    let d011 = cell_distance(c + vec3u(0u, 1u, 1u));
    let d111 = cell_distance(c + vec3u(1u, 1u, 1u));
    let x = vec4f(d100 - d000, d110 - d010, d101 - d001, d111 - d011);
    let v = vec4f(d000, d010, d001, d011) + x * f.x;
    let gx = mix(mix(x.x, x.y, f.y), mix(x.z, x.w, f.y), f.z);
    let gy = mix(v.y - v.x, v.w - v.z, f.z);
    let lower = mix(v.x, v.y, f.y);
    let upper = mix(v.z, v.w, f.y);
    let slope = vec3f(gx, gy, upper - lower);
    return vec4f(slope / max(length(slope), 1e-6), mix(lower, upper, f.z));
}

fn wave(p: vec2f, t: f32) -> f32 {
    return sin(p.y * 5.0 - t * 4.0 + 1.3 * sin(p.x * 2.1)) * 0.5 + sin(p.x * 7.0 + p.y * 3.0 - t * 5.0) * 0.25
        + sin(p.y * 13.0 - p.x * 5.0 - t * 7.0) * 0.25;
}

@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3u) {
    let id = gid.x;
    if (id >= arrayLength(&base)) {
        return;
    }
    let s = base[id];
    let a = object.flows[0].a;
    let force = object.flows[0].center;
    let air = object.flows[0].axis;
    let after = object.flows[0].b;
    let limits = object.flows[1].axis;
    let extra = object.flows[1].b;
    let look = u32(a.x);

    let slice = random3(vec3u(id, object.counts.w, object.counts.z)).x;
    let t = mix(object.time.x, object.time.y, slice);
    let clock = object.time.w + t;

    // Born again and again, each time a little differently.
    var life = a.y;
    if (look != RIVER) {
        life *= 0.7 + 0.6 * random3(vec3u(id, 11u, object.counts.w)).x;
    }
    let size = max(object.flows[2].a.xyz, vec3f(1e-6));
    let slit = object.flows[2].a.w > 0.5;
    // Flames are longest in the middle.
    let out_of_middle = clamp(length(s.position.xz / size.xz), 0.0, 1.0);
    if (look == FIRE && !slit) {
        life *= 1.0 - 0.65 * out_of_middle * out_of_middle;
    }
    let turns = clock / life + s.loose;
    let nth = floor(turns);
    let age = (turns - nth) * life;
    let x = age / life;
    let r = random3(vec3u(id, u32(i32(nth) + 1000000), object.counts.w));
    let r2 = random3(vec3u(id, u32(i32(nth) + 1000000), object.counts.w + 77u));

    var hidden: Posed;
    hidden.position = vec3f(0.0, -1e4, 0.0);
    if (clock - age < limits.x) {
        posed[id] = hidden;
        return;
    }

    let birth = t - age;
    let from_here = opening(birth);
    let scale = length(from_here[0].xyz);
    let start = (from_here * vec4f(s.position, 1.0)).xyz;
    var p = start;
    // Inside a cone around the way the opening points.
    let lean = a.w * sqrt(r.x);
    var turn = r.y * 6.2831853;
    if (!slit) {
        // Outwards from where it left the opening, so that colours stay apart.
        turn = atan2(s.position.z, s.position.x) + (r.y - 0.5) * 0.8;
    }
    let way = vec3f(sin(lean) * cos(turn), cos(lean), sin(lean) * sin(turn));
    let axis = normalize(from_here[1].xyz);
    var v = (from_here * vec4f(way, 0.0)).xyz / scale 
        * a.z * (1.0 + clamp(a.w * 1.4, 0.03, 0.3) * (r.z * 2.0 - 1.0)) * (1.0 - 0.12 * r.x * f32(!slit && look == WATER));
    // What a moving opening throws, it throws along.
    v += (opening(birth + 0.02) * vec4f(s.position, 1.0) - opening(birth - 0.02) * vec4f(s.position, 1.0)).xyz / 0.04;

    let floor_at = limits.y;
    let margin = max(object.flows[1].a.w, 1e-3);
    let half_drop = min(limits.z, 0.02);
    let fall = vec3f(0.0, force.x / force.y, 0.0);
    var left = age;
    var touched = -1.0;
    // An opening inside something, like a bowl or a hand, lets its fluid out first.
    var is_free = false;
    for (var i = 0; i < 72; i++) {
        if (left <= 1e-5) {
            break;
        }
        let near = surface(p);
        let above = p.y - floor_at;
        let clear = min(select(1e3, near.w, is_free), above);
        let fast = length(v) + 0.05;
        // Small steps near things, larger ones in the open. The last 72nd is always reached.
        let h = min(left, clamp(0.8 * (clear - 0.5 * margin) / fast, age / 72.0, age / 20.0));
        let gone = age - left;
        let drift = (clock - left) * extra.z;
        var wind = air.xyz;
        if (force.z > 0.0) {
            // Still at the opening, then more and more restless.
            var restless = abc(p * force.w, drift);
            if (look == SMOKE || look == FIRE) {
                restless = eddies(p * force.w, drift);
            }
            if (look == SMOKE && force.x == 0.0) {
                // Cold mist lies in layers.
                restless.y *= 0.12;
            }
            wind += restless * force.z * smoothstep(0.0, 0.25 * life, gone + 0.05 * life);
        }
        if (extra.y != 0.0) {
            let out = p - from_here[3].xyz;
            wind += cross(axis, out) * extra.y / (1.0 + dot(out, out));
        }
        let keep = exp(-force.y * h);
        let end = wind + fall;
        var next = end + (v - end) * keep;
        if (look == RIVER) {
            // Carried by the current; eddies only push it about in its bed.
            // Pushed aside, it closes again behind whatever stood in its way.
            let gone_by = p - start;
            let aside = gone_by - axis * dot(gone_by, axis);
            let current = axis * a.z + vec3f(wind.x - aside.x * 0.9, 0.0, wind.z - aside.z * 0.9);
            next = current + (v - current) * keep;
            next.y = v.y;
        }
        p += (v + next) * 0.5 * h;
        v = next;
        left -= h;

        let now = surface(p);
        if (now.w >= margin) {
            is_free = true;
        } else if (is_free) {
            var n = now.xyz;
            if (look == RIVER) {
                n = normalize(vec3f(n.x, 0.0, n.z) + vec3f(1e-5, 0.0, 0.0));
            }
            p += n * (margin - now.w);
            let into = dot(v, n);
            if (into < 0.0) {
                v -= n * into * (1.0 + air.w * (0.4 + r2.x));
                if (touched < 0.0) { touched = left; }
            }
            v *= exp(-after.x * h);
        }
        if (p.y < floor_at + half_drop && look != RIVER) {
            p.y = floor_at + half_drop;
            if (v.y < 0.0) {
                let hit = -v.y;
                v.y = hit * air.w * (0.2 + r2.x);
                // A splash goes sideways.
                let away = r2.y * 6.2831853;
                v += vec3f(cos(away), 0.0, sin(away)) * hit * (0.12 + 0.6 * air.w) * r2.z;
                if (touched < 0.0) { touched = left; }
            }
            v *= exp(-after.x * h);
        }
    }

    let sigma = limits.z * s.scale.x * scale * max(1.0 + after.y * x, 0.05);
    var alpha = limits.w * object.look.y * smoothstep(0.0, 0.04, x) * (1.0 - smoothstep(0.75, 1.0, x));
    if (touched >= 0.0) {
        alpha *= exp(-after.w * touched);
    }
    var color = vec3f(unpack2x16float(s.rg), unpack2x16float(s.b).x);
    var thin = vec3f(1.0, 1.0, 1.0);
    var facing = v / max(length(v), 1e-6);
    if (look == SMOKE) {
        // The same smoke in more and more air.
        alpha *= 1.0 / (1.0 + max(after.y, 0.0) * x * 0.6);
        // It comes in puffs, which the eddies draw out into wisps.
        let along = (clock - age) * max(a.z, 0.15) / (3.0 * max(size.x, size.z));
        let puff = puffs(along, 3u) * 0.6 + puffs(along * 2.7 + s.position.x / size.x, 4u) * 0.4;
        alpha *= mix(1.0, smoothstep(0.25, 0.75, puff) * 1.3, extra.w);
    } else if (look == FIRE) {
        let hot = vec3f(1.0, 0.95, 0.85);
        let warm = vec3f(1.0, 0.62, 0.4);
        let dull = vec3f(0.35, 0.09, 0.05);
        color *= mix(mix(hot, warm, smoothstep(0.0, 0.45, x)), dull, smoothstep(0.4, 1.0, x));
        let lick = puffs((clock - age) * 9.0 + s.position.x / size.x * 1.5, 6u) * 0.5 + puffs((clock - age) * 14.0 + s.position.z / size.z * 2.0, 7u) * 0.5;
        alpha *= (1.0 - 0.7 * x) * mix(1.0, smoothstep(0.2, 0.8, lick) * 1.4, smoothstep(0.1, 0.5, x) * extra.w);
    } else if (look == RIVER) {
        let e = 0.03;
        let here = wave(p.xz, clock);
        let slope = vec2f(wave(p.xz + vec2f(e, 0.0), clock) - here, wave(p.xz + vec2f(0.0, e), clock) - here) / e * extra.x;
        facing = normalize(vec3f(-slope.x, 1.0, -slope.y));
        p.y += here * extra.x;
        thin.y = 0.2;
        // The studio light of procedural.rs on the waves.
        let key = max(dot(facing, normalize(vec3f(-0.55, 0.65, 0.52))), 0.0);
        color *= 0.25 + 1.1 * key + 1.5 * pow(key, 24.0);
    }

    // Round, drawn out along the way it moves.
    var pull = v * after.z;
    pull *= min(1.0, 14.0 * sigma / max(length(pull), 1e-9));
    let round = sigma * sigma * thin;
    var result: Posed;
    result.position = p;
    result.alpha_facing = pack_alpha_facing(alpha, facing);
    result.cov_a = vec4f(round.x + pull.x * pull.x, pull.x * pull.y, pull.x * pull.z, round.y + pull.y * pull.y);
    result.cov_b = vec2f(pull.y * pull.z, round.z + pull.z * pull.z);
    result.rg = pack2x16float(color.rg);
    result.b_time = pack2x16float(vec2f(color.b, slice));
    posed[id] = result;
}
