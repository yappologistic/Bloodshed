// The selection: one body of blood that lets go of a row and takes hold of another.
// Two bodies can exist at once, so a jump (wrap-around, reduced motion) wells up in place.
//
// body = [y, h, tail y, tail h][strand y x4][drip y, presence, -, -]
// params 0..2 body A, 3..5 body B, 6 = [inset, radius, dry, -]

fn box(p: vec2<f32>, half: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - half + vec2<f32>(r);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

fn meld(a: f32, b: f32, k: f32) -> f32 {
    let h = max(k - abs(a - b), 0.0) / k;
    return min(a, b) - h * h * k * 0.25;
}

fn strand(p: vec2<f32>, x: f32, y0: f32, y1: f32, r: f32, sway: f32) -> f32 {
    let y = clamp(p.y, min(y0, y1), max(y0, y1));
    let t = (y - y0) / (y1 - y0 + 0.001);
    // Thinnest in the middle, where it will part.
    let rr = r * (1.0 - 0.62 * sin(sat(t) * 3.14159));
    let cx = x + sway * sin(t * 3.14159);
    return length(vec2<f32>(p.x - cx, p.y - y)) - rr;
}

fn body(p: vec2<f32>, i: u32, size: vec2<f32>) -> f32 {
    let a = u_rune.params[i];
    let s = u_rune.params[i + 1u];
    let m = u_rune.params[i + 2u];
    if (m.y < 0.002) { return 1e4; }
    // Most of a list is far from the blood: leave before any of the work. 26 is the most that
    // wander, sag, beads and the film outside the shore can add.
    let top = min(min(a.x, a.z), min(min(s.x, s.y), min(s.z, s.w)));
    let end = max(max(a.x, a.z), max(max(s.x, s.y), max(s.z, s.w)));
    let reach = 0.5 * max(a.y, a.w) + 26.0;
    if (p.y < min(top, m.x) - reach || p.y > max(end, m.x) + reach) { return 1e4; }
    let inset = u_rune.params[6].x;
    let radius = u_rune.params[6].y;
    let cx = size.x * 0.5;
    let hw = cx - inset;
    let h = max(a.y, 1.0);
    let pull = abs(a.x - a.z);
    let e = sat(pull / (h * 0.9));
    // The head keeps its reach and narrows a little while it runs.
    let head_h = 0.5 * h * (1.0 - 0.16 * e) - 2.0;
    // The shore wanders, and hangs lower where the weight is. Both travel with the body.
    let wander = 3.4 * (noise(vec2<f32>(p.x * 0.017 + 5.0, a.x * 0.004)) - 0.5)
        + 1.5 * (noise(vec2<f32>(p.x * 0.055, (p.y - a.x) * 0.03 + 9.0)) - 0.5);
    let down = smoothstep(-0.2 * h, 0.5 * h, p.y - a.x);
    let shape = wander + 2.6 * down * sag(p.x, size.x, floor(a.x * 0.04)) - 1.2 * down;
    var d = box(p - vec2<f32>(cx + 3.0 * wander, a.x), vec2<f32>(hw - 5.0 * e, head_h), min(radius + 6.0 * e, head_h)) - shape;
    if (pull > 0.25) {
        let k = 13.0 * sat(pull / 10.0) + 0.05;
        // The tail thins, draws in from the sides and lets go.
        let left = 1.0 - sat(pull / (h * 2.6));
        let tw = hw * (0.30 + 0.70 * left);
        let tx = (p.x - cx + hw * 0.12 * e) / tw;
        // Torn, not cut: lumpy along its length and drawn to nothing at the ends.
        let lumps = mix(1.0, 0.25 + 1.5 * noise(vec2<f32>(p.x * 0.024 + 3.0, floor(a.x * 0.02))), e * (1.0 - left * 0.5));
        let taper = mix(1.0, sqrt(max(1.0 - tx * tx, 0.0)), sat(1.4 * e));
        let th = 0.5 * a.w * (0.10 + 0.90 * left * left) * lumps * taper;
        d = meld(d, box(p - vec2<f32>(cx - hw * 0.12 * e, a.z + 3.0 * e * (noise(vec2<f32>(p.x * 0.013, 8.0)) - 0.5)), vec2<f32>(tw, max(th, 0.1)), min(radius, max(th, 0.1))) * 0.9 + 7.0 * (1.0 - left) * (1.0 - left), k);
        let dir = sign(a.x - a.z);
        for (var j = 0; j < 4; j++) {
            let fj = f32(j);
            let x = cx + hw * (-0.78 + 0.52 * fj + 0.07 * sin(fj * 5.1));
            let r0 = 9.0 - 1.7 * abs(fj - 1.3);
            let part = r0 * (1.0 - pull / (h * (1.5 + 0.55 * fj * (3.4 - fj) * 0.6)));
            if (part > 0.0) {
                d = meld(d, strand(p, x, a.x, mix(a.z, s[j], 0.6), part, 5.0 * dir * e), k);
            }
            // What stays behind beads up, then hurries after the rest.
            let lag = abs(a.x - s[j]);
            let bead = (1.2 + 2.6 * fract(fj * 0.618 + 0.3)) * sat(lag / 14.0);
            if (bead > 0.2) {
                d = meld(d, length(p - vec2<f32>(x + 26.0 * (fract(fj * 0.37) - 0.5), mix(s[j], m.x, 0.5))) - bead, 5.0);
            }
        }
    }
    // A bead or two that never made it back.
    let bx = hw * (0.55 + 0.3 * sin(a.x * 0.031));
    let bead0 = length(p - vec2<f32>(cx + bx, a.x + 0.5 * h + 1.6)) - 1.55;
    let bead1 = length(p - vec2<f32>(cx + bx + 7.5, a.x + 0.5 * h + 0.4)) - 0.85;
    d = min(d, min(bead0, bead1) + 4.0 * e);
    // Welling up, soaking away.
    let gone = 1.0 - m.y;
    if (gone > 0.002) {
        let ragged = (fbm(p * 0.05 + vec2<f32>(3.0, a.x)) - 0.42) * 26.0;
        d += gone * (0.5 * h + 6.0 + ragged * gone) + gone * 0.05 * abs(p.x - cx) * 0.4;
    }
    return d;
}

fn shore(p: vec2<f32>, size: vec2<f32>) -> f32 {
    return min(body(p, 0u, size), body(p, 3u, size));
}

// One soft window on the still surface, dragged behind the body as it goes.
fn sheen(p: vec2<f32>, i: u32, size: vec2<f32>) -> f32 {
    let a = u_rune.params[i];
    let m = u_rune.params[i + 2u];
    let at = vec2<f32>(size.x * 0.27 + 0.9 * (a.x - a.z), mix(a.x, a.z, 0.22) - a.y * 0.33);
    let bend = 3.0 * (noise(vec2<f32>(p.x * 0.019, 2.0)) - 0.5);
    let q = (p - at - vec2<f32>(0.0, bend)) / vec2<f32>(size.x * 0.15, 2.3);
    // Crisp above, where it meets the sky; soft below.
    let s = exp(-q.x * q.x - q.y * q.y * select(0.35, 1.6, q.y < 0.0));
    return s * m.y * (0.055 - 0.030 * sat(abs(a.x - a.z) / 20.0));
}

// 1 where the blood may shine: along the shore of a body that lies still in its own row, front
// and tail, further than 0.44 of its height from its middle, where no text can be. Rows are read
// through it, so it stays dark behind the middle of a row, and everywhere while it is on its way
// across rows that are not its own.
fn shine(p: vec2<f32>, i: u32) -> f32 {
    let a = u_rune.params[i];
    let there = u_rune.params[i + 2u].y;
    if (there < 0.002) { return 1.0; }
    let away = max(abs(a.x - u_rune.params[i + 2u].z), abs(a.z - u_rune.params[i + 2u].z));
    let moving = sat((away - 0.4) / 4.0) + sat(4.0 * (1.0 - there));
    return smoothstep(0.32, 0.44, abs(p.y - a.x) / max(a.y, 1.0)) * (1.0 - sat(moving));
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let size = u_rune.size;
    let p = in.uv * size;
    let d = shore(p, size);
    if (d > 9.0) { return vec4<f32>(0.0); }
    let e = 0.5;
    var g = vec2<f32>(0.0, 0.0);
    if (d > -16.0) {
        g = vec2<f32>(shore(p + vec2<f32>(e, 0.0), size) - d, shore(p + vec2<f32>(0.0, e), size) - d) / e;
    }
    let s = (sheen(p, 0u, size) + sheen(p, 3u, size)) * sat(-d * 0.35);
    let w = blood(p, d, g, 6.5, 3.4, s, u_rune.params[6].z);
    let c = film(w.color);
    let l = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    let shines = min(shine(p, 0u), shine(p, 3u));
    let most = mix(0.026, 1.0, shines);
    // Bends over towards the ceiling instead of being cut off at it.
    let k = most / (most + max(l - 0.6 * most, 0.0) * 0.9 + 1e-5);
    let bent = select(c, c * min((0.6 * most + 0.4 * most * (1.0 - k)) / max(l, 1e-5), 1.0), l > 0.6 * most);
    return held(bent, w.alpha, select(select(BLOOD_MOST, ROW_MOST, shines > 0.0), 1.0, shines >= 1.0));
}
