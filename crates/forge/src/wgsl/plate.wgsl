// Small ironwork: buttons, fields, switches, cards. Lit once and left alone.
// params 0 = [kind, corner, on, seed]
//
// kinds: 0 raised iron, 1 a trough cut into it, 2 enamel in an iron cartouche, 3 iron with blood
// in the seam, 4 a card rimmed in iron, 5 dull boss, 6 wax seal, 7 a socket, 8 a cut stone,
// 9 a channel, 10 a rail, 11 a chain. `on` is how full, for those that fill.

// Brightest a plate may be under its label, in linear luminance. See `ink`'s contrast test.
const LABEL: f32 = 0.10;

// Develops a plate `deep` points inside its edge, where it has a label on it that no metal may outshine.
fn labelled(c: vec3<f32>, a: f32, deep: f32) -> vec4<f32> {
    let l = film(c);
    let over = dot(l, vec3<f32>(0.2126, 0.7152, 0.0722)) / LABEL;
    if (over <= 1.0 || deep <= 0.0) { return develop(c, a); }
    return rune_from_srgb(vec4<f32>(rune_linear_to_srgb(l / over), sat(a)));
}

// Corners are bitten out, as a smith notches a plate to seat it.
fn tablet(p: vec2<f32>, half: vec2<f32>, bite: f32) -> f32 {
    let q = abs(p) - half;
    let slab = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0);
    return max(slab, bite - length(abs(p) - half));
}

fn outline(p: vec2<f32>, size: vec2<f32>, kind: i32, corner: f32) -> f32 {
    let half = size * 0.5 - vec2<f32>(0.75);
    let q = p - size * 0.5;
    if (kind == 5) { return length(q) - half.y; }
    if (kind == 6) {
        // Wax runs out unevenly under a stamp.
        let a = atan2(q.y, q.x);
        return length(q) - half.y + 0.9 + 0.75 * sin(a * 3.0 + 0.8) + 0.5 * sin(a * 5.0 + 2.1);
    }
    if (corner < 0.0) {
        let r = half.y;
        return length(vec2<f32>(max(abs(q.x) - half.x + r, 0.0), q.y)) - r;
    }
    return tablet(q, half, corner);
}

fn mirror(n: vec3<f32>) -> vec3<f32> { return vec3<f32>(2.0 * n.z * n.xy, 2.0 * n.z * n.z - 1.0); }

const KEY: vec3<f32> = vec3<f32>(-0.4811, -0.6014, 0.6381);

const GOLD: vec3<f32> = vec3<f32>(0.74, 0.44, 0.17) * PINS;

// A round bead of old gold at `c`: rgb and cover.
fn pin(p: vec2<f32>, c: vec2<f32>, r: f32, px: f32) -> vec4<f32> {
    let q = (p - c) / r;
    let l = dot(q, q);
    let a = sat((1.0 - sqrt(l)) * r / px + 0.5);
    let n = vec3<f32>(q * 0.94, sqrt(max(1.0 - l * 0.88, 0.05)));
    return vec4<f32>(room(mirror(normalize(n)), 0.26, 0.06) * GOLD + GOLD * 0.012, a);
}

// Iron seen from above with normal `n`: what most of the small parts are made of.
fn iron(n: vec3<f32>, worn: f32) -> vec3<f32> {
    let f0 = mix(vec3<f32>(0.045, 0.043, 0.046) * HIDE, vec3<f32>(0.34, 0.33, 0.33) * BARE, worn);
    return room(mirror(n), 0.34, 0.5) * f0 + vec3<f32>(0.0085, 0.0072, 0.0078) * DUST * (sat(dot(n, KEY)) * 3.6 + 0.35);
}

// Blood lying in something, `y` -1..1 across it.
fn blood(y: f32, stain: f32) -> vec3<f32> {
    let n = normalize(vec3<f32>(0.0, y * 1.1, 1.0));
    // Dark where it is deep, lit through where it thins at its shores, more so below.
    let shoal = y * y * abs(y) * select(0.40, 1.0, y > 0.0);
    let body = dye(vec3<f32>(0.052, 0.0007, 0.0017)) * (0.35 + 1.1 * stain) + dye(vec3<f32>(0.230, 0.0018, 0.0050)) * shoal * (0.5 + 0.8 * stain);
    let top = exp(-pow((y + 0.52) / 0.16, 2.0));
    return body + room(mirror(n), 0.16, 0.0) * fresnel(0.045, n.z) * 0.35 + vec3<f32>(0.060, 0.045, 0.052) * top * (0.25 + stain);
}

fn socket(q: vec2<f32>, r: f32, px: f32, seed: f32) -> vec4<f32> {
    let l = length(q);
    let g = q / max(l, 1e-3);
    let wide = r * 0.27;
    let t = (r - l) / wide;
    let a = sat((r - l) / px + 0.5);
    // The ring is round in section; inside it the wall goes down into the dark.
    let s = clamp(1.0 - 2.0 * t, -1.0, 1.0);
    let mark = noise(vec2<f32>(atan2(q.y, q.x) * 9.0 + seed * 7.0, l * 0.7)) - 0.5;
    var c = iron(normalize(vec3<f32>(g * s * 1.25 + mark * 0.30, 1.0)), sat(0.5 - abs(s)) * (0.5 + mark));
    let hole = sat((t - 1.0) * wide / px + 0.5);
    c = mix(c, vec3<f32>(0.0022, 0.0013, 0.0016) * BED + vec3<f32>(0.010, 0.0072, 0.0072) * sat(0.4 * g.y + 0.1) * sat(l / r), hole);
    return vec4<f32>(c, a);
}

// Seven crown facets split in two round a lopsided table, each with its own share of light.
fn stone(q0: vec2<f32>, r: f32, px: f32, seed: f32) -> vec4<f32> {
    let q = q0 / r;
    let l = length(q);
    let a = sat((1.0 - l) * r / px + 0.5);
    let k = 6.2832 / 7.0;
    let turn = atan2(q.y + 0.05, q.x + 0.04) + seed * 1.7;
    let i = floor(turn / k);
    let w = turn - (i + 0.5) * k;
    let rim = length(q + vec2<f32>(0.04, 0.05)) * cos(w);
    let half = select(0.0, 1.0, w > (hash2(vec2<f32>(i + 9.0, seed)) - 0.5) * 0.3);
    var id = vec2<f32>(i * 2.0 + half, seed + 3.0);
    var lean = 0.55;
    if (rim < 0.47) { id = vec2<f32>(floor(dot(q, vec2<f32>(0.55, 0.83)) * 1.9 + 0.35) + 40.0, seed); lean = 0.10; }
    let tone = hash2(id);
    let dir = vec2<f32>(cos((i + 0.25 + 0.5 * half) * k - seed * 1.7), sin((i + 0.25 + 0.5 * half) * k - seed * 1.7));
    let n = normalize(vec3<f32>(dir * lean + (tone - 0.5) * 0.25, 1.0));
    // Lit from the upper left, so the glow gathers on the far side, low.
    let low = sat(0.42 + 0.62 * dot(q, vec2<f32>(0.42, 0.78)));
    let flash = smoothstep(0.62, 0.95, tone);
    var c = dye(vec3<f32>(0.30, 0.0022, 0.0060)) * (0.05 + low * low * (0.35 + 1.1 * tone) + 0.55 * flash);
    c += room(mirror(n), 0.12, 0.4) * fresnel(0.075, n.z) * 0.6;
    return vec4<f32>(c * mix(0.45, 1.0, smoothstep(1.0, 0.86, l)), a);
}

// Links face-on and edge-on by turns, at a pitch of 15 points.
fn chain(p: vec2<f32>, size: vec2<f32>, on: f32, px: f32) -> vec4<f32> {
    // The last of the hold pulls it apart from the middle.
    let part = smoothstep(0.90, 1.0, on) * 26.0;
    let side = select(-1.0, 1.0, p.x > size.x * 0.5);
    let x = p.x - side * part - size.x * 0.5;
    if (x * side < 0.0) { return vec4<f32>(0.0); }
    let y = p.y - size.y * 0.5 - 0.7 * sin(p.x * 0.045 + 1.0);
    let cell = floor(x / 15.0);
    let u = x - (cell + 0.5) * 15.0;
    let ring = vec2<f32>(max(abs(u) - 4.2, 0.0) * sign(u), y);
    let away = length(ring);
    let wire = 1.35;
    let s = (away - 3.4) / wire;
    let face = sat((1.0 - abs(s)) * wire / px + 0.5);
    let gf = ring / max(away, 1e-3) * clamp(s, -1.0, 1.0);
    // Edge-on, one sits over each join.
    let v = u - sign(u) * 7.5;
    let bar = vec2<f32>(max(abs(v) - 3.6, 0.0) * sign(v), y);
    let sb = length(bar) / 1.5;
    let edge_on = sat((1.0 - sb) * 1.5 / px + 0.5);
    let g = mix(gf, bar / 1.5, edge_on);
    let mark = noise(vec2<f32>(p.x * 0.9, p.y * 1.7)) - 0.5;
    var c = iron(normalize(vec3<f32>(g * 1.3 + mark * 0.35, 1.0)), sat(0.55 - length(g)) * 0.7);
    // Blood climbs it from the left.
    let wet = smoothstep(on * size.x + 6.0, on * size.x - 6.0, p.x) * step(0.004, on);
    c = mix(c, c * dye(vec3<f32>(0.9, 0.25, 0.25)) + dye(vec3<f32>(0.150, 0.0016, 0.0040)) * (0.5 + 0.8 * sat(g.y + 0.4)), wet * 0.85);
    let ends = smoothstep(0.0, 26.0, p.x) * smoothstep(0.0, 26.0, size.x - p.x);
    return vec4<f32>(c, max(face, edge_on) * ends);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let size = u_rune.size;
    let p = in.uv * size;
    let kind = i32(u_rune.params[0].x + 0.5);
    let corner = u_rune.params[0].y;
    let on = u_rune.params[0].z;
    let seed = u_rune.params[0].w;
    let px = 1.0 / u_rune.scale;
    let mid = p - size * 0.5;
    if (kind == 7) {
        var c = socket(mid, size.y * 0.5 - 0.5, px, seed);
        for (var i = 0; i < 4; i++) {
            let a = 0.7854 + 1.5708 * f32(i);
            let bead = pin(p, size * 0.5 + vec2<f32>(cos(a), sin(a)) * size.y * 0.365, 1.25, px);
            c = vec4<f32>(mix(c.rgb, bead.rgb, bead.a), c.a);
        }
        return develop(c.rgb, c.a);
    }
    if (kind == 8) {
        let c = stone(mid, size.y * 0.335, px, seed);
        return develop(c.rgb, c.a);
    }
    if (kind == 11) {
        let c = chain(p, size, on, px);
        return develop(c.rgb, c.a);
    }
    if (kind == 10) {
        // A drawn bar with a collar near each end; the thread of blood lies in a groove along it.
        let ends = size.x * 0.5 - abs(mid.x);
        let tall = 2.9 * sqrt(sat(ends / 13.0)) + 0.25;
        let s = mid.y / tall;
        let mark = noise(vec2<f32>(p.x * 0.16, p.y * 2.6)) - 0.5;
        var c = iron(normalize(vec3<f32>(mark * 0.15, s * 1.25 + mark * 0.35, 1.0)), sat(0.5 - abs(s)) * (0.6 + mark));
        let groove = sat((1.05 - abs(mid.y)) / px + 0.5) * sat((ends - 13.0) / px);
        let full = smoothstep(px, -px, p.x - (11.0 + on * (size.x - 22.0)));
        c = mix(c, mix(vec3<f32>(0.0024, 0.0016, 0.0018) * BED, blood(0.9, 0.9), full), groove);
        var a = sat((1.0 - abs(s)) * tall / px + 0.5) * sat(ends / px);
        let collar = vec2<f32>(abs(abs(mid.x) - (size.x * 0.5 - 13.0)) / 1.3, abs(mid.y) / 4.1);
        let band = sat((1.0 - collar.x) * 1.3 / px + 0.5) * sat((1.0 - collar.y) * 4.1 / px + 0.5);
        let gold = room(mirror(normalize(vec3<f32>(0.0, mid.y / 4.1 * 1.2, 1.0))), 0.26, 0.06) * GOLD;
        c = mix(c, gold, band);
        return develop(c, max(a, band));
    }
    let d = outline(p, size, min(kind, 7), select(corner, -1.0, kind == 9));
    let a = sat(0.5 - d / px);
    if (a <= 0.0) { return vec4<f32>(0.0); }
    let e = 0.4;
    let g = vec2<f32>(outline(p + vec2<f32>(e, 0.0), size, kind, corner) - d, outline(p + vec2<f32>(0.0, e), size, kind, corner) - d) / e;

    // File marks along the plate, slow hammer blows under them.
    let q = p + vec2<f32>(seed * 37.0, seed * 91.0);
    let file = noise(vec2<f32>(q.x * 0.10, q.y * 3.1)) - 0.5;
    let blow = vec2<f32>(noise(q * 0.085) - 0.5, noise(q * 0.085 + vec2<f32>(31.0, 7.0)) - 0.5);
    let stain = fbm(q * 0.045 + vec2<f32>(3.0, 50.0));

    var bevel = 2.4;
    var way = 1.0;
    if (kind == 1) { bevel = 2.0; way = -1.0; }
    if (kind == 4) { bevel = 2.8; }
    if (kind == 2) { bevel = 4.2; }
    let t = sat(-d / bevel);
    var tilt = (1.0 - t) * (1.0 - t) * 1.5 + (1.0 - t) * 0.35;
    if (kind >= 5) {
        let r = sat(1.0 + d / (size.y * 0.5));
        tilt = r / sqrt(max(1.0 - r * r * 0.86, 0.05)) * 0.8;
    }
    var n = normalize(vec3<f32>(g * tilt * way + blow * 0.34 + vec2<f32>(0.0, file * 0.16), 1.0));
    let look = mirror(n);
    let key = sat(dot(n, KEY));
    let proud = smoothstep(0.55, 1.0, t) * (1.0 - smoothstep(1.0, 1.6, -d / bevel));

    if (kind == 2) {
        // The cartouche: a worn iron rim, a dark seam, then enamel fired deep into the plate.
        let rim = 2.6;
        let deep = -d - rim;
        var c = iron(normalize(vec3<f32>(g * clamp(1.0 + d / rim * 2.0, -1.0, 1.0) * 1.1 + blow * 0.4 + vec2<f32>(0.0, file * 0.3), 1.0)), proud * 0.7);
        // The floor under the glass was cut with a graver in waves before it was fired.
        let wave = sin((p.y + 2.2 * sin(p.x * 0.085 + seed) + 1.3 * noise(q * 0.12)) * 2.1);
        let glint = 0.5 + 0.5 * wave;
        let pool = 1.0 - exp(-max(deep, 0.0) * 0.17);
        let low = sat(mid.y / size.y + 0.5);
        // Thin at the edge, so darker iron shows; it gathers light along the bottom.
        var e = dye(vec3<f32>(0.090, 0.0010, 0.0026)) * (0.06 + 0.95 * pool * (0.45 + 0.9 * stain));
        e *= 0.80 + 0.32 * glint * pool;
        e += dye(vec3<f32>(0.165, 0.0014, 0.0040)) * low * low * low * pool * (0.65 + 0.95 * stain);
        // The glass itself stands proud and bends away at its edge.
        let m = normalize(vec3<f32>(g * exp(-max(deep, 0.0) * 0.55) * 1.3 + blow * 0.10, 1.0));
        e += room(mirror(m), 0.09, 0.3) * fresnel(0.055, m.z) * 0.75;
        e += vec3<f32>(0.020, 0.022, 0.026) * smoothstep(0.52, 0.10, low + 0.05 * sin(p.x * 0.03 + seed * 2.0)) * smoothstep(1.0, 4.0, deep);
        c = mix(c, e, sat(deep / px + 0.5));
        c *= 1.0 - 0.75 * exp(-pow(deep / 0.6, 2.0));
        let bead = pin(vec2<f32>(abs(mid.x), mid.y), vec2<f32>(size.x * 0.5 - 1.9, 0.0), 1.5, px);
        return labelled(mix(c, bead.rgb, bead.a), a, deep - 4.5);
    }
    if (kind == 9) {
        // The wall, then the bed, then blood up to its level with a rounded front.
        let inner = -d - 2.4;
        let half = size.y * 0.5 - 3.2;
        let y = clamp(mid.y / half, -1.0, 1.0);
        var c = iron(normalize(vec3<f32>(g * clamp(1.0 + d / 1.2, -1.0, 1.0) * 1.2 + blow * 0.4, 1.0)), proud * 0.6);
        c = mix(c, vec3<f32>(0.0024, 0.0015, 0.0018) * BED * (0.7 + 0.6 * stain), sat(inner / px + 0.5));
        let front = 3.0 + on * (size.x - 6.0);
        let nose = front - half * (1.0 - sqrt(max(1.0 - y * y, 0.0))) - p.x;
        let wet = sat(nose / px + 0.5) * sat((inner - 0.2) / px + 0.5) * step(0.002, on);
        let swell = exp(-max(nose, 0.0) * 0.16);
        c = mix(c, blood(y, 0.45 + 0.8 * stain) * (1.0 + 0.7 * swell), wet);
        return develop(c, a);
    }
    if (kind == 6) {
        // Wax: soft, a little light under its skin, the nail stamped in it.
        let c0 = p - size * 0.5;
        let stem = max(abs(c0.x) - 0.75, abs(c0.y) - size.y * 0.25);
        let arm = max(abs(c0.y + size.y * 0.09) - 0.75, abs(c0.x) - size.y * 0.16);
        let mark = 1.0 - smoothstep(-0.5, 0.6, min(stem, arm));
        let ring = 1.0 - smoothstep(0.3, 1.1, abs(d + size.y * 0.13));
        n = normalize(vec3<f32>(g * tilt * 0.8 + blow * 0.8 - vec2<f32>(0.35, 0.45) * ring, 1.0));
        let body = dye(vec3<f32>(0.30, 0.0045, 0.0100)) * (0.30 + 1.1 * sat(dot(n, KEY)));
        return develop(body * (1.0 - 0.72 * mark) + room(mirror(n), 0.34, 1.0) * fresnel(0.05, n.z) * 0.55, a);
    }

    var f0 = vec3<f32>(0.040, 0.038, 0.041) * FACE;
    var diffuse = vec3<f32>(0.0080, 0.0068, 0.0074) * DUST;
    var rough = 0.36 + file * 0.12;
    if (kind == 5) {
        // Dull iron: it scatters what falls on it and mirrors next to nothing.
        diffuse = vec3<f32>(0.034, 0.030, 0.032) * DUST * (0.75 + 0.5 * stain);
        rough = 0.75;
    } else {
        let worn = sat(proud * (0.55 + 0.9 * (stain - 0.35)) + 0.25 * file * proud);
        f0 = mix(f0, vec3<f32>(0.42, 0.41, 0.41) * BARE, worn);
        rough = mix(rough, 0.20, worn);
        let rust = smoothstep(0.66, 0.84, stain) * (1.0 - worn) * 0.5;
        diffuse = mix(diffuse, vec3<f32>(0.036, 0.0095, 0.0045) * CRUST, rust);
    }
    var c = room(look, rough, select(0.55, 0.0, kind == 5)) * f0 + diffuse * (key * 3.6 + 0.35);
    if (kind == 1) {
        // A trough holds its own dark, deepest under the upper lip.
        let bed = smoothstep(0.7, 1.0, t);
        let shade = 1.0 - 0.6 * exp(-max(-d - bevel, 0.0) * 0.28) * sat(0.6 - g.y);
        c = mix(c, vec3<f32>(0.0030, 0.0019, 0.0022) * BED * shade * (0.7 + 0.6 * stain), bed);
        // Blood standing in it, when it is on.
        c = mix(c, dye(vec3<f32>(0.115, 0.0016, 0.0036)) * (0.55 + 0.9 * stain) + room(look, 0.2, 0.0) * 0.02, bed * on);
    }
    if (kind == 4) {
        let inside = smoothstep(bevel, bevel + 0.8, -d);
        let hollow = vec3<f32>(0.0036, 0.0024, 0.0028) * BED * (0.75 + 0.5 * fbm(p * 0.03 + vec2<f32>(9.0)));
        c = mix(c, hollow, inside);
        // Silver let in along the inside, tarnished in places.
        let wire = 1.0 - smoothstep(0.15, 0.55 + px * 0.5, abs(-d - bevel - 2.4));
        c += vec3<f32>(0.20, 0.205, 0.22) * INLAY * wire * smoothstep(0.30, 0.62, stain + 0.25 * key) * 0.55;
    }
    if (kind == 3) {
        // Something has been here: blood stands in the groove inside the edge.
        let groove = exp(-pow((-d - bevel - 1.1) / 0.95, 2.0));
        let wet = groove * smoothstep(0.15, 0.95, noise(vec2<f32>(p.x * 0.021 + seed, p.y * 0.05 + 4.0)) + 0.30 * g.y + 0.10);
        c = mix(c, dye(vec3<f32>(0.24, 0.0028, 0.0070)), wet * 0.92);
        c += vec3<f32>(0.10, 0.09, 0.10) * wet * sat(-g.y) * 0.5;
    }
    if (kind == 0 || kind == 3) { return labelled(c, a, -d - bevel - 3.5); }
    return develop(c, a);
}
