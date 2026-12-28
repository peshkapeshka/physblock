// Hot air along the walls of a balloon: the heat picture climbs and sways a little.
// uv.y is the height above the gas's lower edge; alpha holds that edge's fraction of a block.
fn pipeline_fragment(input: PipelineInput) -> vec4<f32> {
    if !input.front_facing { discard; }
    let height = input.uv.y;
    let wall = height + (input.color.a * 255.0 - 1.0) / 254.0;
    let sway = 0.05 * sin(wall * 2.3 + frame.time * 1.7);
    let heat = pipeline_texture(vec2<f32>(input.uv.x + sway, wall - frame.time * 0.8));
    // Thin at the lower edge, then slowly denser.
    let body = 1.0 - exp(-2.5 * max(height, 0.0));
    return vec4<f32>(heat.rgb * 0.85, heat.a * body * 0.35);
}
