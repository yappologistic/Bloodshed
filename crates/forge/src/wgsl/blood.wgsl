// Blood as a body of liquid on stone. Its colour is only ever what is left of the light after
// crossing it: scarlet where it is a film, black where it is deep. Its shape carries the light:
// the shore is fat where gravity gathers it and thin where it is stretched.

struct Wet { color: vec3<f32>, alpha: f32 };

// Two or three heavy places along the lower shore.
fn sag(x: f32, w: f32, seed: f32) -> f32 {
    let a = (x - w * (0.17 + 0.09 * sin(seed * 1.7))) / 46.0;
    let b = (x - w * (0.60 + 0.12 * sin(seed * 2.9 + 1.0))) / 70.0;
    let c = (x - w * (0.88 + 0.05 * sin(seed * 4.1))) / 26.0;
    return 1.0 * exp(-a * a) + 0.75 * exp(-b * b) + 1.25 * exp(-c * c);
}

// `d` distance to the shore (inside negative), `g` its gradient, `gather` how far in the
// meniscus reaches on level ground, `deep` depth of the middle, `sheen` light from the key
// already placed by the caller, `dry` 0 wet .. 1 a crust.
fn blood(p: vec2<f32>, d: f32, g: vec2<f32>, gather: f32, deep: f32, sheen: f32, dry: f32) -> Wet {
    let px = 1.0 / u_rune.scale;
    let slow = fbm(p * vec2<f32>(0.013, 0.030));
    if (d > px) {
        // A film left on the stone, broken where it has already run off.
        let film = exp(-d * 0.62) * smoothstep(0.38, 0.72, noise(p * vec2<f32>(0.085, 0.16)) + 0.10 * g.y);
        return Wet(dye(vec3<f32>(0.060, 0.0022, 0.0040)) * (1.0 - 0.6 * dry), 0.62 * film);
    }
    let cover = sat(0.5 - d / px * 0.8);
    // Which way this bit of shore hangs.
    let low = sat(g.y * 0.5 + 0.5);
    let w = gather * (0.55 + 1.05 * low * low + 0.75 * (slow - 0.45));
    let t = sat(-d / w);
    let q = 1.0 - t;
    let h = sqrt(max(1.0 - q * q, 0.0));
    let depth = deep * (0.75 + 0.5 * low * q);
    let tilt = depth / w * q / max(h, 0.16);
    let ripple = vec2<f32>(
        noise(p * vec2<f32>(0.030, 0.070)) - 0.5,
        noise(p * vec2<f32>(0.026, 0.060) + vec2<f32>(40.0, 7.0)) - 0.5);
    var n = normalize(vec3<f32>(g * tilt + ripple * 0.10 * h, 1.0));
    var rough = 0.045;
    var crack = 0.0;
    if (dry > 0.001) {
        let c1 = abs(noise(p * 0.16) - 0.5) + 0.35 * abs(noise(p * 0.45 + vec2<f32>(9.0)) - 0.5);
        crack = smoothstep(0.045, 0.0, c1) * dry * t;
        let gr = vec2<f32>(noise(p * 1.7) - 0.5, noise(p * 1.7 + vec2<f32>(31.0)) - 0.5);
        n = normalize(n + vec3<f32>(gr * 0.5 * dry, 0.0));
        rough = mix(rough, 0.55, dry);
    }
    // Beer-Lambert, there and back.
    let thick = h * depth * (0.55 + 0.95 * slow) + 0.10;
    let left = exp(-vec3<f32>(0.95, 7.5, 5.6) * thick);
    let key = sat(dot(n, vec3<f32>(-0.48, -0.60, 0.64)));
    var body = left * vec3<f32>(0.30, 0.030, 0.036) * (0.30 + 0.70 * key);
    // Light trapped in the shoulder of a fat shore.
    body += vec3<f32>(0.13, 0.0018, 0.0036) * SHOULDER * q * h * (0.25 + 0.75 * low) * (0.35 + 0.9 * slow);
    body = dye(body);
    if (MOLTEN > 0.0) {
        // It cools from above: black plates adrift on it, the melt showing between them.
        let m = p * vec2<f32>(0.052, 0.085) + vec2<f32>(0.0, slow);
        let seam = abs(noise(m) - 0.5) + 0.40 * abs(noise(m * 2.7 + vec2<f32>(7.0, 3.0)) - 0.5);
        let skin = smoothstep(0.045, 0.16, seam) * (0.55 + 0.45 * t) * MOLTEN;
        let fire = vec3<f32>(0.62, 0.125, 0.008) * (0.35 + 0.65 * q) * h;
        body = mix(body + fire * (1.0 - smoothstep(0.0, 0.075, seam)), vec3<f32>(0.0085, 0.0068, 0.0064) * (0.5 + 1.2 * key), skin);
        rough = mix(rough, 0.42, skin);
    }
    body = mix(body, dye(vec3<f32>(0.026, 0.008, 0.006)) * (0.5 + key) * (0.7 + 0.6 * noise(p * 0.9)), dry * 0.88);
    body *= 1.0 - 0.8 * crack;
    let f = fresnel(0.040, n.z);
    let r = reflect(vec3<f32>(0.0, 0.0, -1.0), n);
    // The ember bed is coals, not a tube light: it catches in places.
    let coals = smoothstep(0.42, 0.75, noise(vec2<f32>(p.x * 0.031, 3.0)));
    var spec = room(r, rough, 0.12 + 0.88 * coals) * f;
    spec += vec3<f32>(0.80, 0.90, 1.05) * sheen;
    return Wet(body + spec * mix(1.0, 0.30, dry), cover);
}

// Straight alpha, developed.
fn lay(w: Wet) -> vec4<f32> {
    return develop(w.color, w.alpha);
}
