// Evaluate the weave on the output pixel grid. Fade unresolved detail to its
// mean brightness where the ribbon folds or the window is small.
fn ribbon_light(uv: vec2<f32>, travel: f32, phase: f32) -> f32 {
    let tau = 6.2831853;
    let angle = tau * (uv.x + travel) + phase;
    let mid = 0.53 + 0.13 * sin(angle) + 0.046 * sin(2.0 * angle + phase);
    let spread = 0.072 + 0.044 * cos(angle - 0.65);
    let dy = uv.y - mid;
    let across = dy / spread;
    let envelope = max(0.0, 1.0 - across * across);
    let cycles = across * 8.0 + 0.55 * sin(angle);
    let resolved = 1.0 - smoothstep(0.15, 0.5, fwidth(cycles));
    let crest = max(0.0, cos(tau * cycles));
    let fibre = mix(0.2122, crest * crest * crest, resolved);
    let halo = 1.0 - smoothstep(0.06, 0.34, abs(dy));
    return 0.14 * halo / (1.0 + 32.0 * dy * dy) + envelope * (0.16 + 0.42 * fibre);
}

fn shade(input: ShaderInput) -> vec4<f32> {
    let violet = vec3<f32>(173.0, 118.0, 182.0) *
        ribbon_light(input.uv, input.time / 52.0, 2.1);
    let tide = mix(violet, vec3<f32>(80.0, 194.0, 188.0),
        ribbon_light(input.uv, -input.time / 36.0, 0.0));
    // Keep the unlit surround black. Dither only where a ribbon contributes light.
    let colour = select(vec3<f32>(0.0), dither(tide / 255.0, input.frag_coord), any(tide > vec3<f32>(0.0)));
    return vec4<f32>(colour, 1.0);
}
