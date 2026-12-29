// Hold to confirm: blood rises in the row until it is full.
// params 0 = [level, trailing level, radius, dry]

fn box(p: vec2<f32>, half: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - half + vec2<f32>(r);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

fn surface(x: f32, size: vec2<f32>) -> f32 {
    let u = u_rune.params[0];
    let rush = clamp((u.x - u.y) * 9.0, -1.0, 1.0);
    let ph = u.x * 21.0;
    let slosh = (sin(x * 0.031 + ph) + 0.55 * sin(x * 0.073 - ph * 1.7) + 0.3 * sin(x * 0.151 + ph * 2.3)) * 1.9 * rush;
    let calm = 0.5 * sin(x * 0.02 + 1.3) * sat(u.x * 6.0);
    // It climbs the walls of the vessel.
    let wall = min(x, size.x - x);
    let cling = 3.2 * exp(-wall * 0.22) * sat(u.x * 8.0);
    return size.y * (1.0 - u.x) + slosh + calm - cling + 2.0 * (1.0 - u.x) - 3.5 * smoothstep(0.93, 1.0, u.x);
}

fn shore(p: vec2<f32>, size: vec2<f32>) -> f32 {
    let r = u_rune.params[0].z;
    let vessel = box(p - size * 0.5, size * 0.5 - vec2<f32>(0.75), r);
    let top = (surface(p.x, size) - p.y) * 0.96;
    return max(vessel, top);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let size = u_rune.size;
    let p = in.uv * size;
    if (u_rune.params[0].x <= 0.001) { return vec4<f32>(0.0); }
    let d = shore(p, size);
    if (d > 0.7) { return vec4<f32>(0.0); }
    let e = 0.35;
    let g = vec2<f32>(shore(p + vec2<f32>(e, 0.0), size) - d, shore(p + vec2<f32>(0.0, e), size) - d) / e;
    var w = blood(p, d, g, 6.0, 3.0, 0.0, u_rune.params[0].w);
    // A brighter skin where it is still climbing.
    // At the walls only: it passes behind the row's text, which has to stay readable.
    let skin = exp(-abs(p.y - surface(p.x, size)) * 0.42) * (1.0 - smoothstep(0.95, 1.0, u_rune.params[0].x));
    let wall = min(p.x, size.x - p.x);
    w.color += dye(vec3<f32>(0.14, 0.003, 0.006)) * skin * (0.12 + 0.88 * exp(-wall * wall * 0.004));
    return held(film(w.color), w.alpha, select(1.0, ROW_MOST, abs(p.y / size.y - 0.5) < 0.44));
}
