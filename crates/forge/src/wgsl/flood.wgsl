// Blood over the whole window while it changes its skin: it rises, covers everything, and drains
// away. Drawn in pieces, one for the panel and one for each picture of metal, cut to its shape.
// params 0 = [level 0..1 rising 1..2 draining, x, y of this piece in the window, cut to texture 0]
// params 1 = [window w, h], 2 = the blood that rises, 3 = the blood that drains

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

// Where its surface stands above `x`. Rising it heaves; draining it leaves runs behind.
fn surface(x: f32, level: f32, h: f32) -> f32 {
    let slow = noise(vec2<f32>(x * 0.011, 2.0));
    let runs = noise(vec2<f32>(x * 0.024, 5.0));
    let fine = noise(vec2<f32>(x * 0.075, 8.0));
    if (level <= 1.0) {
        let e = level * level * (3.0 - 2.0 * level);
        return mix(h + 60.0, -70.0, e) + (slow - 0.5) * 90.0 + (fine - 0.5) * 10.0;
    }
    let t = level - 1.0;
    let e = t * t * (1.6 - 0.6 * t);
    return mix(-70.0, h + 230.0, e) + (slow - 0.5) * 70.0 - 170.0 * runs * runs * (0.80 + 0.35 * fine) * smoothstep(0.0, 0.5, t);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let level = u_rune.params[0].x;
    if (level <= 0.0 || level >= 2.0) { return vec4<f32>(0.0); }
    let p = in.uv * u_rune.size + u_rune.params[0].yz;
    let win = u_rune.params[1].xy;
    let top = surface(p.x, level, win.y);
    // Measured square to the surface, or the sides of a run would look torn.
    let lean = (surface(p.x + 1.0, level, win.y) - top);
    let depth = (p.y - top) / sqrt(1.0 + lean * lean);
    if (depth < -1.0) { return vec4<f32>(0.0); }
    var cover = sat(depth * u_rune.scale + 0.5);
    if (u_rune.params[0].w > 0.5) { cover *= smoothstep(0.62, 0.95, rune_tex0(in.uv).a); }
    if (cover <= 0.0) { return vec4<f32>(0.0); }
    // Thick and black in its body, thin and lit through along its edge.
    let blood = mix(u_rune.params[2].rgb, u_rune.params[3].rgb, smoothstep(0.80, 1.30, level + 0.25 * (noise(p * 0.012) - 0.5)));
    let swell = noise(p * vec2<f32>(0.012, 0.007) + vec2<f32>(0.0, level * 1.3));
    var c = blood * (0.10 + 0.16 * swell + 0.95 * exp(-depth * 0.13));
    // The rounded edge catches the window; the body has a slow sheen.
    let bend = exp(-depth * 0.30);
    let n = normalize(vec3<f32>(-lean * bend * 0.7 + (swell - 0.5) * 0.5, bend * 1.3 * -1.0, 1.0));
    let k = sat(dot(n, normalize(vec3<f32>(-0.28, -0.62, 1.0))));
    c += vec3<f32>(0.62, 0.68, 0.76) * (0.55 * pow(k, 90.0) * bend + 0.018 * pow(k, 14.0));
    return rune_from_srgb(vec4<f32>(rune_linear_to_srgb(c), cover));
}
