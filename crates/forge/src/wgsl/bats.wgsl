// Bats: one crossing over the crown, or a crowd that bursts from behind the heart, follows the
// frame round its corners and is gone. They fly behind the iron and the panel.
// params 0 = [progress 0..1, how many, heart x, heart y]

fn sat(x: f32) -> f32 { return clamp(x, 0.0, 1.0); }
fn roll(i: f32, k: f32) -> f32 { return fract(sin(i * 12.9898 + k * 78.233) * 43758.5453); }

// The trailing edge hangs in arcs between the fingers.
fn hem(x: f32) -> f32 {
    var a = vec2<f32>(0.05, 0.24);
    var b = vec2<f32>(0.40, 0.40);
    if (x > 0.72) { a = vec2<f32>(0.72, 0.30); b = vec2<f32>(1.0, 0.02); }
    else if (x > 0.40) { a = b; b = vec2<f32>(0.72, 0.30); }
    let s = sat((x - a.x) / (b.x - a.x));
    return mix(a.y, b.y, s) - 0.11 * sin(s * 3.14159);
}
// From the shoulder up to the wrist, and out to the tip.
fn arm(x: f32) -> f32 {
    if (x < 0.36) { return mix(-0.04, -0.27, pow(sat(x / 0.36), 0.8)); }
    let s = sat((x - 0.36) / 0.64);
    return mix(-0.27, 0.0, s * s) - 0.05 * sin(s * 3.14159);
}

// Cover, how thin it is, and how near the leading edge, for a bat of half span 1 at the origin.
// `up` -1..1 is where its wings are.
fn bat(q: vec2<f32>, up: f32, soft: f32) -> vec3<f32> {
    // Raised or lowered wings are seen shorter, and the tips come after the wrists.
    let x = abs(q.x) / (1.0 - 0.22 * abs(up));
    let y = q.y + up * (0.62 * x - 0.24 * x * x) - 0.05 * up;
    let lead = arm(x);
    let wing = min(min(y - lead, hem(x) - y), (1.0 - x) * 0.6);
    // The bones the skin is stretched on, from the wrist to every point of the hem.
    var bone = 1.0;
    for (var k = 0; k < 2; k++) {
        let tip = select(vec2<f32>(0.40, 0.40), vec2<f32>(0.72, 0.30), k == 1);
        let v = tip - vec2<f32>(0.36, -0.25);
        let w = vec2<f32>(x, y) - vec2<f32>(0.36, -0.25);
        bone = min(bone, length(w - v * sat(dot(w, v) / dot(v, v))));
    }
    let ax = abs(q.x);
    let trunk = (1.0 - length((q - vec2<f32>(0.0, 0.07)) / vec2<f32>(0.105, 0.25))) * 0.10;
    let head = 0.085 - length(q - vec2<f32>(0.0, -0.20));
    let ears = min(0.040 - abs(ax - 0.060) - max(-0.22 - q.y, 0.0) * 0.34, min(q.y + 0.37, -0.20 - q.y));
    let solid = max(trunk, max(head, ears));
    let d = max(wing, solid);
    let thin = sat(wing / 0.05) * sat((bone - 0.012) / 0.03) * (1.0 - sat(solid / 0.03 + 0.5));
    return vec3<f32>(smoothstep(-soft, soft, d), thin, exp(-max(y - lead, 0.0) * 22.0) * step(solid, 0.02));
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let t = u_rune.params[0].x;
    if (t <= 0.0 || t >= 1.0) { return vec4<f32>(0.0); }
    let size = u_rune.size;
    let p = in.uv * size;
    let n = i32(u_rune.params[0].y);
    let heart = u_rune.params[0].zw;
    var c = vec4<f32>(0.0);
    for (var i = 0; i < min(n, 13); i++) {
        let f = f32(i);
        // The first are far off, small and soft; the last is close.
        let near = (f + 0.5) / 13.0;
        var at: vec2<f32>;
        var span = mix(11.0, 34.0, near * near);
        var s = t;
        if (n == 1) {
            at = vec2<f32>(mix(-40.0, size.x + 40.0, t), heart.y - 8.0 + 15.0 * cos(t * 8.0) - 8.0 * sin(t * 3.14159));
            span = 25.0;
        } else {
            // To the left and to the right in turn, along the top and down past the corner.
            s = sat((t - roll(f, 1.0) * 0.24) / (0.50 + 0.26 * roll(f, 5.0)));
            let side = select(-1.0, 1.0, i % 2 == 0);
            let far = (1.0 - pow(1.0 - s, 1.5)) * (size.x * 0.5 + 60.0 + 190.0 * roll(f, 2.0));
            let turn = size.x * 0.5 - 24.0;
            let over = max(far - turn, 0.0);
            let lane = mix(20.0, 66.0, roll(f, 3.0));
            at = vec2<f32>(
                heart.x + side * (min(far, turn) + 12.0 * sin(over * 0.02)),
                mix(heart.y, lane, sat(far / 150.0)) + 9.0 * sin(s * 9.0 + f * 2.0) + over,
            );
            // It comes out from behind the heart, and falls behind.
            span *= 0.35 + 0.65 * sat(s * 4.0);
        }
        let lean = 0.30 * sin(t * 7.0 + f * 2.0);
        let r = (p - at) / span;
        if (dot(r, r) > 1.5) { continue; }
        let q = vec2<f32>(r.x * cos(lean) + r.y * sin(lean), r.y * cos(lean) - r.x * sin(lean));
        let up = sin(t * mix(78.0, 50.0, near) + f * 1.7);
        let haze = select((1.0 - near) * 0.085, 0.0, n == 1);
        let b = bat(q, up, 0.9 / (span * u_rune.scale) + haze);
        // Night, with a little of the lamp through the skin, and the window on the leading edge.
        let col = vec3<f32>(0.0045, 0.0035, 0.0045) + vec3<f32>(0.022, 0.0062, 0.0060) * b.y
            + vec3<f32>(0.085, 0.095, 0.115) * b.z;
        let show = smoothstep(0.0, 0.10, s) * (1.0 - smoothstep(0.80, 1.0, s));
        // The window ends here, and nobody should see where.
        let edge = min(min(p.x, size.x - p.x), min(p.y, size.y - p.y));
        let a = b.x * show * smoothstep(0.0, 9.0, edge) * mix(0.72, 1.0, near);
        c = vec4<f32>(mix(c.rgb, col, a), a + c.a * (1.0 - a));
    }
    // What was gathered is already weighed by its cover.
    return rune_from_srgb(vec4<f32>(rune_linear_to_srgb(c.rgb), c.a));
}
