// Полупрозрачные грани с текстурой Create.
fn pipeline_fragment(input: PipelineInput) -> vec4<f32> {
    return input.color * pipeline_texture(input.uv);
}
