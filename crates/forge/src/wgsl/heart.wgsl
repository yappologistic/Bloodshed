// The stone: two traced light layers, the room's and the ember's, mixed by the beat. On a beat it
// draws in a little, more at the apex than at the vessels, as muscle does.
@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let beat = u_rune.params[0].x;
    let still = u_rune.params[0].y;
    let from = vec2<f32>(0.46, 0.30);
    let away = in.uv - from;
    let squeeze = beat * still * (0.030 + 0.045 * clamp(away.y, 0.0, 1.0));
    let uv = from + away * (1.0 + squeeze);
    let rim = min(min(uv.x, uv.y), min(1.0 - uv.x, 1.0 - uv.y));
    let a = rune_tex0_srgb(uv);
    let own = rune_srgb_to_linear(a.rgb);
    let ember = rune_srgb_to_linear(rune_tex1_srgb(uv).rgb);
    let lit = own * (1.0 + 0.10 * beat) + ember * (0.05 + 1.05 * beat);
    return rune_from_srgb(vec4<f32>(rune_linear_to_srgb(lit), a.a * step(0.0, rim)));
}
