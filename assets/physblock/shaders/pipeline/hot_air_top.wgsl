// Hot air under the ceiling and over the floor of a balloon: the heat picture drifts in a slow curve.
// Alpha is how full it is there.
fn pipeline_fragment(input: PipelineInput) -> vec4<f32> {
    if !input.front_facing { discard; }
    let drift = vec2<f32>(0.3 * sin(frame.time * 0.35), -0.45 * frame.time);
    let heat = pipeline_texture(input.uv + drift);
    return vec4<f32>(heat.rgb * 0.85, heat.a * input.color.a * 0.35);
}
