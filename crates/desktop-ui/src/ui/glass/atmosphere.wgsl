// One pass at the device pixel grid. All animated frequencies are integer
// multiples of the phase, so wrapping the clock never cuts between frames.
fn glow(d: f32) -> f32 {
    return exp2(-d * d);
}

fn ribbon(d: f32, spread: f32, pixel: f32) -> f32 {
    let v = d / spread;
    let ridge = max(0.0016, pixel);
    let fibres = 0.5 + 0.5 * cos(v * 38.0);
    let resolved = 1.0 - smoothstep(0.03, 0.08, pixel / spread);
    return 0.19 * glow(d / 0.125) + 0.24 * glow(v * 1.3)
        + 0.16 * glow(v) * mix(0.2, fibres * fibres * fibres, resolved)
        + 0.26 * glow(d / 0.012) + 0.55 * glow(d / ridge)
        + 0.22 * glow((abs(d) - spread) / ridge);
}

fn waterline(uv: vec2<f32>, t: f32, pixel: f32) -> vec3<f32> {
    let x = uv.x;
    let a = 0.47 + 0.11 * sin(5.2*x - t) + 0.062 * sin(10.0*x + 2.0*t + 0.6)
        + 0.035 * sin(16.0*x - t + 0.9);
    let b = 0.49 + 0.12 * sin(7.7*x + t + 2.4) - 0.10 * sin(4.9*x - 2.0*t + 1.7);
    let cold = mix(vec3<f32>(0.01, 0.94, 0.73), vec3<f32>(0.15, 0.28, 1.0), smoothstep(0.0, 0.58, x));
    let warm = mix(vec3<f32>(1.0, 0.28, 0.05), vec3<f32>(1.0, 0.70, 0.23), smoothstep(0.52, 0.96, x));
    let blue = ribbon(uv.y - a, 0.072 + 0.044*cos(8.1*x + t), pixel);
    let gold = ribbon(uv.y - b, 0.058 + 0.04*sin(9.0*x - t), pixel);
    let crest = 0.33 + 0.22*sin(t);
    let shine = glow((x - crest) / 0.10) * glow((uv.y - a) / 0.017)
        + glow((x - 0.69 - 0.18*cos(t)) / 0.08) * glow((uv.y - b) / 0.015);
    return cold * blue * (1.0 - smoothstep(0.5, 0.94, x))
        + warm * gold * smoothstep(0.27, 0.69, x) + vec3<f32>(0.52 * shine);
}

fn curtain(uv: vec2<f32>, t: f32) -> vec3<f32> {
    let x = uv.x + 0.06*sin(t);
    let edge = 0.64 + 0.13*sin(7.0*x+t) + 0.05*sin(16.0*x-2.0*t) - 0.64*uv.x;
    let rays = 0.75 + 0.18*sin(72.0*x + 1.5*sin(41.0*x+t)) + 0.07*sin(164.0*x-t);
    let y = edge - uv.y;
    let height = 0.24 + 0.10*sin(21.0*x+t);
    let light = 0.2*glow(y / 0.14) + rays * (0.36*glow(y/0.033)
        + 0.6*glow(y/height)*smoothstep(-0.016, 0.048, y));
    let blue = mix(vec3<f32>(0.59, 0.11, 1.0), vec3<f32>(0.04, 0.78, 1.0), smoothstep(0.04, 0.35, x));
    let tint = mix(blue, vec3<f32>(0.1, 1.0, 0.55), smoothstep(0.34, 0.52, x));
    return light * tint * (1.0 - smoothstep(0.38, 0.77, uv.x));
}

fn beacon(uv: vec2<f32>, t: f32) -> vec3<f32> {
    let d = uv - vec2<f32>(0.66 + 0.17*cos(t), 0.51 + 0.06*sin(t));
    let slope = 0.21 + 0.36*sin(2.0*t);
    let ray = (d.y - slope*d.x) / (abs(d.x) + 0.025);
    let cone = (0.55*glow(ray*3.8) + 0.22*glow(ray*12.0)) * smoothstep(-0.01, 0.07, -d.x)
        * (1.0 + 0.11*cos(31.0*ray)) * glow(d.x / 0.55);
    let centre = length(d * vec2<f32>(1.8, 1.0));
    let amber = vec3<f32>(1.0, 0.40, 0.08) * (cone + 0.44*glow(centre / 0.22));
    let flare = glow(centre / 0.042) + 0.6*glow(d.y / 0.005)*glow(d.x / 0.19);
    let haze = glow(length((uv-vec2<f32>(0.06, 0.72))*vec2<f32>(4.4, 3.4)));
    return amber + vec3<f32>(1.0, 0.79, 0.37)*flare + vec3<f32>(0.01, 0.23, 0.42)*haze;
}

fn eclipse(uv: vec2<f32>, t: f32, pixel: f32) -> vec3<f32> {
    let d = (uv - vec2<f32>(0.62 + 0.045*sin(t), 0.93)) * vec2<f32>(1.9, 1.0);
    let radius = 0.76 + 0.04*cos(t);
    let rim = length(d) - radius;
    let colour = mix(vec3<f32>(0.14, 0.37, 1.0), vec3<f32>(1.0, 0.19, 0.06), smoothstep(-0.3, 0.38, d.x));
    let halo = 0.39*glow(rim / select(0.033, 0.153, rim > 0.0));
    let orbit = 0.17*glow((rim - 0.055)/pixel) + 0.09*glow((rim - 0.12)/pixel);
    let sun = 0.47 + 0.30*sin(2.0*t);
    let spot = length(d + radius*vec2<f32>(cos(sun), sin(sun)));
    return colour * (halo + orbit + 0.46*glow(rim/0.012) + 0.74*glow(rim/pixel))
        + vec3<f32>(0.36, 0.73, 1.0) * (glow(spot/0.05) + 0.52*glow(spot/0.16));
}

fn shade(input: ShaderInput) -> vec4<f32> {
    let uv = input.uv;
    let t = input.time;
    let pixel = max(0.0015, 1.4 / input.device_size.y);
    var light: vec3<f32>;
    switch i32(input.params[0].x) {
        case 1: { light = curtain(uv, t) + 0.78*curtain(1.0-uv, -t); }
        case 2: { light = beacon(uv, t); }
        case 3: { light = eclipse(uv, t, pixel); }
        default: { light = waterline(uv, t, pixel); }
    }
    // Fade into the black hero seam and leave unlit pixels completely alone.
    // Keep a lower ceiling at the left margin under shelf headings.
    let edge = smoothstep(0.0, 0.13, min(uv.y, 1.0-uv.y));
    let gain = input.params[0].y * edge * (0.42 + 0.58*smoothstep(0.0, 0.32, uv.x));
    let peak = max(light.r, max(light.g, light.b));
    let alpha = gain * min(0.61, max(0.0, peak - 0.012) * 0.82);
    if alpha < 0.002 { return vec4<f32>(0.0); }
    let tint = mix(light/peak, input.colors[0].rgb, input.params[0].z);
    let noise = dither(vec3<f32>(0.0), input.frag_coord);
    return vec4<f32>(clamp(tint + noise / alpha, vec3<f32>(0.0), vec3<f32>(1.0)), alpha);
}
