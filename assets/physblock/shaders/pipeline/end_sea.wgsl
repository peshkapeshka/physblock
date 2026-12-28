// A layer of the End sea: bright stars in the layer's colour, and a haze where there are none.
fn pipeline_fragment(input: PipelineInput) -> vec4<f32> {
    let stars = pipeline_texture(fract(input.uv)).rgb;
    let light = max(stars.r, max(stars.g, stars.b));
    let haze = 0.03 * (1.0 - light);
    return vec4<f32>(input.color.rgb * mix(stars, vec3<f32>(light), 0.25) + input.color.rgb * haze, input.color.a);
}
