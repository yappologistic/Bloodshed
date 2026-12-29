// A channel cut in the iron under the query, fed from the heart above its middle.
// params 0 = [fill, trailing fill, throb, origin 0..1]

fn course(x: f32) -> f32 {
    return 1.1 * sin(x * 0.021 + 0.7) + 0.55 * sin(x * 0.057 + 2.0);
}

fn channel(p: vec2<f32>, size: vec2<f32>) -> f32 {
    let mid = size.y * 0.5 + course(p.x);
    let end = min(p.x, size.x - p.x);
    let r = 1.55 * smoothstep(0.0, 90.0, end) + 0.12 + 0.28 * (noise(vec2<f32>(p.x * 0.05, 1.0)) - 0.5);
    return abs(p.y - mid) - r;
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let size = u_rune.size;
    let p = in.uv * size;
    let u = u_rune.params[0];
    let d = channel(p, size);
    let px = 1.0 / u_rune.scale;
    let from = size.x * u.w;
    let reach = max(from, size.x - from);
    let run = abs(p.x - from) / reach;
    let front = u.x;
    // Pressure comes in waves while it runs.
    let throb = u.z * exp(-pow((run - front * 0.5) * 3.0, 2.0));
    let dd = d - throb * 0.9;
    // The cut: dark inside, a lit lip on the side that faces the window.
    let lip = sat(1.0 - abs(d - 0.35) / 0.8);
    let below = step(size.y * 0.5 + course(p.x), p.y);
    var col = mix(vec3<f32>(0.006, 0.005, 0.006), vec3<f32>(0.20, 0.21, 0.235) * INLAY * below + vec3<f32>(0.012), lip * 0.6);
    var a = sat(0.5 - (d - 0.9) / (px + 0.6)) * smoothstep(0.0, 40.0, min(p.x, size.x - p.x));
    // The blood in it, with a bulging head.
    let ahead = (run - front) * reach;
    // The head narrows to a thread well before it ends, and the thread is never thicker than the cut.
    let taper = smoothstep(0.0, 1.0, sat(-ahead / 70.0));
    let nose = dd + 2.4 * (1.0 - taper) + max(ahead, 0.0) * 0.5;
    if (front > 0.002 && nose < 1.2) {
        let e = 0.3;
        let g = vec2<f32>(channel(p + vec2<f32>(e, 0.0), size) - d, channel(p + vec2<f32>(0.0, e), size) - d) / e;
        let w = blood(p, nose + 0.25, g, 1.6, 1.2, 0.0, 0.0);
        let lit = w.color + dye(vec3<f32>(0.75, 0.020, 0.035)) * (0.10 + 0.55 * throb + 0.8 * exp(-abs(ahead + 26.0) * 0.05) * (1.0 - smoothstep(0.96, 1.0, front)));
        let k = sat(0.5 - (nose + 0.25) / px);
        col = mix(col, lit, k);
        a = max(a, k);
    }
    // Light it throws on the metal around it.
    let spill = exp(-max(dd, 0.0) * 0.55) * (throb * 0.35 + 0.10 * exp(-max(ahead, 0.0) * 0.08)) * step(0.002, front);
    let sa = spill * (1.0 - a);
    let c = col * a + dye(vec3<f32>(0.42, 0.010, 0.018)) * sa;
    let oa = a + sa * 0.55;
    return develop(c / max(oa, 0.001), oa);
}
