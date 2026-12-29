// The stone's light on the metal that holds it. Adds light only: premultiplied, no coverage.
@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let beat = u_rune.params[0].x;
    let k = rune_tex0_srgb(in.uv).r;
    if (k < 0.01) { return vec4<f32>(0.0); }
    let answer = k * k;
    let glow = answer * (0.35 + 1.9 * beat);
    let c = rune_linear_to_srgb(vec3<f32>(1.0, 0.035, 0.050) * glow);
    if (u_rune.srgb_blend != 0u) { return vec4<f32>(c, 0.0); }
    return vec4<f32>(rune_srgb_to_linear(c), 0.0);
}
