// Bats: one crossing over the crown, or a crowd that bursts from behind the heart and is gone.
// params 0 = [progress 0..1, how many, heart x, heart y]

fn sat(x: f32) -> f32 { return clamp(x, 0.0, 1.0); }
fn roll(i: f32, k: f32) -> f32 { return fract(sin(i * 12.9898 + k * 78.233) * 43758.5453); }

// Cover of a bat of half span 1 at the origin; `up` -1..1 is where its wings are.
fn bat(q: vec2<f32>, up: f32, soft: f32) -> vec2<f32> {
    let x = abs(q.x);
    // Shoulder to wrist rises with the beat, wrist to tip trails behind it.
    let spine = -up * (0.62 * sin(min(x, 0.55) * 2.4) - 0.55 * max(x - 0.55, 0.0) * (1.0 + 0.6 * up)) - 0.03;
    let web = 0.40 * pow(sat(1.0 - x), 0.65) * (0.52 + 0.48 * abs(cos(x * 7.4)));
    let wing = min(min(q.y - spine + 0.045 * (1.0 - x), spine + web - q.y), 1.0 - x);
    let trunk = 1.0 - length((q - vec2<f32>(0.0, 0.10)) / vec2<f32>(0.085, 0.23));
    let ear = min(q.y + 0.24 + 1.4 * abs(x - 0.055), -0.05 - q.y);
    let ears = min(0.040 - abs(x - 0.055) - max(-0.10 - q.y, 0.0) * 0.40, min(q.y + 0.215, 0.02 - q.y));
    let d = max(max(wing, trunk * 0.09), min(ears, ear + 1.0));
    return vec2<f32>(sat(d / soft + 0.5), sat(1.0 - (q.y - spine + 0.05) / 0.10) * step(x, 0.98));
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
        let own = 0.75 + 0.5 * roll(f, 1.0);
        var at: vec2<f32>;
        var span: f32;
        var show = 1.0;
        if (n == 1) {
            // Over the crown from the left, dipping towards the heart.
            at = vec2<f32>(mix(-30.0, size.x + 30.0, t), heart.y - 4.0 + 26.0 * cos(t * 9.0) * (0.4 + t) - 20.0 * sin(t * 3.14159));
            span = 26.0;
        } else {
            // Each leaves on its own bearing and a little after the one before.
            let s = sat((t - f * 0.018) / 0.76);
            let bearing = (f + 0.5 + 0.6 * (roll(f, 2.0) - 0.5)) / f32(n) * 6.2832;
            let far = (1.0 - pow(1.0 - s, 1.7)) * size.x * 0.62 * own;
            let curl = 0.9 * s * (roll(f, 3.0) - 0.5) * 2.0;
            at = heart + vec2<f32>(cos(bearing + curl), sin(bearing + curl) * 0.72) * far;
            span = 9.0 + 30.0 * s * own;
            show = smoothstep(0.0, 0.08, s) * (1.0 - smoothstep(0.72, 1.0, s));
        }
        if (show <= 0.0) { continue; }
        let lean = 0.35 * sin(t * 7.0 + f * 2.0);
        let r = (p - at) / span;
        let q = vec2<f32>(r.x * cos(lean) + r.y * sin(lean), r.y * cos(lean) - r.x * sin(lean));
        if (abs(q.x) > 1.05 || abs(q.y) > 1.05) { continue; }
        let up = sin(t * 62.0 * own + f * 1.7);
        let b = bat(q, up, 1.4 / (span * u_rune.scale));
        // Black, with the window's cold light along the leading edge.
        let col = mix(vec3<f32>(0.0060, 0.0040, 0.0050), vec3<f32>(0.105, 0.115, 0.135), b.y);
        let a = b.x * show;
        c = vec4<f32>(mix(c.rgb, col, a), a + c.a * (1.0 - a));
    }
    return rune_from_srgb(vec4<f32>(rune_linear_to_srgb(c.rgb), c.a));
}
