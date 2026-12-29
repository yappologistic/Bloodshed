// The mark arriving: the stone in its seat, and canes that swing in round it from the foot up.
// params 0 = [how far the canes have closed 0..1, beat 0..1]; texture 0 the stone, 1 the canes

fn over(a: vec4<f32>, b: vec4<f32>) -> vec4<f32> { return a + b * (1.0 - a.a); }

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let closed = u_rune.params[0].x;
    let beat = u_rune.params[0].y;
    let mid = vec2<f32>(0.5, 0.487);
    let d = in.uv - mid;
    // A beat draws the stone in a little and lights it; iron does not move.
    let core = rune_tex0_srgb(mid + d * (1.0 + 0.035 * beat * smoothstep(0.36, 0.20, length(d))));
    let l = rune_srgb_to_linear(core.rgb);
    let red = max(l.r - max(l.g, l.b) * 2.0, 0.0);
    var c = vec4<f32>(l + vec3<f32>(1.1, 0.012, 0.010) * red * beat, 1.0) * core.a;
    if (closed > 0.0) {
        // 0 at the foot, 1 at the cleft, the same on both sides.
        let turn = 1.0 - abs(atan2(d.x, -d.y)) / 3.14159265;
        let k = clamp((closed * 1.45 - turn) / 0.45, 0.0, 1.0);
        let left = (1.0 - k) * (1.0 - k) * (1.0 - k);
        let cane = rune_tex1_srgb(mid + d / (1.0 + 0.26 * left));
        let warm = vec3<f32>(0.16, 0.007, 0.006) * beat * smoothstep(0.44, 0.26, length(d));
        c = over(vec4<f32>(rune_srgb_to_linear(cane.rgb) + warm, 1.0) * cane.a * smoothstep(0.0, 0.35, k), c);
    }
    if (c.a <= 0.0) { return vec4<f32>(0.0); }
    return rune_from_srgb(vec4<f32>(rune_linear_to_srgb(c.rgb / c.a), c.a));
}
