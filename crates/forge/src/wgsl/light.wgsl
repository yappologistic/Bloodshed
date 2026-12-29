// The room every material stands in: one cold lancet window high on the left, a strip of night
// sky behind on the right, an ember bed below. All colours linear, all lengths in points.

fn sat(x: f32) -> f32 { return clamp(x, 0.0, 1.0); }

fn hash2(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.xyx) * vec3<f32>(0.1031, 0.1030, 0.0973));
    q = q + vec3<f32>(dot(q, q.yzx + vec3<f32>(33.33)));
    return fract((q.x + q.y) * q.z);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (vec2<f32>(3.0) - 2.0 * f);
    return mix(
        mix(hash2(i), hash2(i + vec2<f32>(1.0, 0.0)), u.x),
        mix(hash2(i + vec2<f32>(0.0, 1.0)), hash2(i + vec2<f32>(1.0, 1.0)), u.x), u.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    return 0.55 * noise(p) + 0.29 * noise(p * 2.03 + vec2<f32>(17.1, 3.7)) + 0.16 * noise(p * 4.11 + vec2<f32>(5.2, 11.3));
}

fn edge(x: f32, half: f32, soft: f32) -> f32 {
    return smoothstep(half + soft, half - soft, abs(x));
}

// Light arriving from direction `d` (z towards the viewer, y down), seen through a lobe `r` wide.
// `coals` 0..1 is how much of the ember bed this point can see.
fn room(d: vec3<f32>, r: f32, coals: f32) -> vec3<f32> {
    // The window: a tall pointed arch with a mullion, 2:5, cold.
    let k = vec3<f32>(-0.4811, -0.6014, 0.6381);
    let kx = vec3<f32>(0.7982, 0.0, 0.6024);
    let ky = vec3<f32>(-0.3623, 0.7988, 0.4800);
    let z = dot(d, k);
    var c = vec3<f32>(0.0);
    if (z > 0.05) {
        let u = dot(d, kx) / z;
        let v = dot(d, ky) / z;
        let s = 0.035 + r * 0.85;
        let arch = 0.30 - 0.55 * max(-0.28 - v, 0.0);
        let pane = edge(u, max(arch, 0.0), s) * smoothstep(-0.78 - s, -0.78 + s, v) * smoothstep(0.62 + s, 0.62 - s, v);
        let bars = 1.0 - (1.0 - smoothstep(0.012, 0.045, abs(u))) * (1.0 - sat(r * 6.0));
        c += WINDOW * pane * bars * 9.0 / (1.0 + 9.0 * r);
    }
    // Overcast from the clerestory, a cold line along anything that faces up.
    c += vec3<f32>(0.42, 0.50, 0.62) * smoothstep(-0.30, -0.90, d.y) * 1.5;
    let sky = edge(d.x - 0.84, 0.10, 0.10 + r * 0.6) * smoothstep(0.55, -0.35, d.y) * smoothstep(-0.2, 0.3, d.z + 0.2);
    c += vec3<f32>(0.30, 0.38, 0.52) * sky * 0.9;
    let ember = smoothstep(0.15, 0.95, d.y + r * 0.2);
    c += vec3<f32>(1.0, 0.26, 0.09) * COALS * ember * ember * 0.95 * coals;
    c += mix(vec3<f32>(0.020, 0.022, 0.028), vec3<f32>(0.040, 0.012, 0.010) * BOUNCE, sat(d.y * 0.5 + 0.5));
    return c;
}

fn fresnel(f0: f32, c: f32) -> f32 {
    let m = 1.0 - sat(c);
    let m2 = m * m;
    return f0 + (1.0 - f0) * m2 * m2 * m;
}

// Filmic shoulder, then out through the prelude so both blend spaces come out right.
fn film(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3<f32>(0.0));
    return clamp((x * (2.51 * x + vec3<f32>(0.03))) / (x * (2.43 * x + vec3<f32>(0.59)) + vec3<f32>(0.14)), vec3<f32>(0.0), vec3<f32>(1.0));
}

// Straight alpha for the screen, where it is never brighter than `most` in linear luminance, the
// slab that shows through included: text is read on it.
fn held(c: vec3<f32>, alpha: f32, most: f32) -> vec4<f32> {
    let a = sat(alpha);
    let share = max(most - SLAB_MOST * (1.0 - a), 0.0) / max(a * dot(c, vec3<f32>(0.2126, 0.7152, 0.0722)), 1e-5);
    return rune_from_srgb(vec4<f32>(rune_linear_to_srgb(c * min(1.0, share)), a));
}

fn develop(c: vec3<f32>, a: f32) -> vec4<f32> {
    return rune_from_srgb(vec4<f32>(rune_linear_to_srgb(film(c)), sat(a)));
}
