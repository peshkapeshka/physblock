fn physblock_belt_model(
    game: &Game<'_>,
    draw: &mut BlockEntityDraw,
    model: ModelRef,
    options: TerrainModelOptions<'_>,
    color: u32,
) -> std::ops::ControlFlow<Result<(), TerrainModelError>> {
    // Лента ремня: та же модель с тем же спрайтом, каждый кадр меняются только сдвиг текстуры,
    // место и свет. Движок каждый раз заново проверяет и считает модель целиком (дважды), а
    // здесь её вершины посчитаны один раз тем же кодом. Всё прочее идёт обычным путём.
    use horizon_client::mesher::Vertex;
    use mod_api::__private::game::Fields;
    use std::ops::ControlFlow::{Break, Continue};

    struct Face {
        vertices: [Vertex; 4],
        /// Нормаль до поворота (у незатенённых — ноль).
        normal: glam::Vec3,
        /// Текстура грани прокручивается.
        moving: bool,
    }
    struct Ribbon {
        slot: u32,
        source: String,
        target: String,
        scale: [f32; 2],
        faces: Vec<Face>,
    }
    thread_local! {
        static RIBBONS: std::cell::RefCell<(u64, Vec<Ribbon>)> = const { std::cell::RefCell::new((0, Vec::new())) };
    }

    let Some(shift) = options.uv_shift else { return Continue(()) };
    let fields = model.fields();
    let plain = matches!(options.material, TerrainMaterial::Model)
        && matches!(options.shade, TerrainShade::Model)
        && options.uv_shrink_ratio == 0.0
        && options.tint & 0xFF_FFFF == 0xFF_FFFF
        && color == u32::MAX;
    if !plain
        || !shift.offset.iter().chain(&shift.scale).all(|v| v.is_finite())
        || super::native_block_entity_draw::block_state_from_slot(fields.slot).is_some()
        || fields.generation != game.standalone_geometry.generation()
    {
        return Continue(());
    }
    let pose = draw.pose();
    let normals = glam::Mat3::from_mat4(pose).inverse().transpose();
    if !pose.is_finite() || !normals.is_finite() {
        return Continue(());
    }
    RIBBONS.with_borrow_mut(|(generation, ribbons)| {
        if *generation != fields.generation {
            ribbons.clear();
            *generation = fields.generation;
        }
        let known = ribbons.iter().position(|r| {
            r.slot == fields.slot && r.scale == shift.scale && r.source == shift.source_sprite && r.target == shift.target_sprite
        });
        let index = match known {
            Some(index) => index,
            None => {
                let found = game.standalone_geometry.instance_slot(fields.slot)
                    .and_then(|_| game.pack.render.model_catalog.model_by_slot(fields.slot));
                let Some(found) = found else { return Continue(()) };
                let layers = &game.pack.render.sprite_layers;
                let bake = |offset: [f32; 2]| {
                    let mut out: Vec<Vertex> = Vec::new();
                    let options = TerrainModelOptions::default()
                        .with_uv_shift(mod_api::TerrainUvShift::new(shift.source_sprite, shift.target_sprite, shift.scale, offset));
                    draw_model(
                        &found.faces,
                        glam::Mat4::IDENTITY,
                        0,
                        engine_options(options, u32::MAX),
                        |name: &str| layers.get(name).or_else(|| layers.get(name.strip_prefix("minecraft:")?)).copied(),
                        |v| out.push(v),
                    )
                    .then_some(out)
                };
                // Грани, которых сдвиг не касается, при любом сдвиге одинаковы.
                let (Some(still), Some(moved)) = (bake([0.0; 2]), bake([1.0; 2])) else { return Continue(()) };
                let faces = still.as_chunks::<4>().0.iter().zip(moved.as_chunks::<4>().0).map(|(a, b)| Face {
                    vertices: *a,
                    normal: glam::Vec3::new(a[0].glint_uv[0], a[0].glint_uv[1], f32::from_ne_bytes(a[0].normal.map(|b| b as u8))),
                    moving: a[0].uv != b[0].uv,
                });
                let faces = faces.collect();
                if ribbons.len() >= 256 {
                    ribbons.clear();
                }
                ribbons.push(Ribbon {
                    slot: fields.slot,
                    source: shift.source_sprite.to_owned(),
                    target: shift.target_sprite.to_owned(),
                    scale: shift.scale,
                    faces,
                });
                ribbons.len() - 1
            }
        };
        let light = game.native_draw_light(draw);
        let out = draw.vertices_mut();
        out.reserve(ribbons[index].faces.len() * 4);
        for face in &ribbons[index].faces {
            let n = (normals * face.normal).normalize_or_zero();
            let normal = n.z.to_ne_bytes().map(|b| b as i8);
            let offset = if face.moving { shift.offset } else { [0.0; 2] };
            for v in &face.vertices {
                out.push(Vertex {
                    pos: pose.transform_point3(glam::Vec3::from_array(v.pos)).to_array(),
                    uv: [v.uv[0] + offset[0], v.uv[1] + offset[1]],
                    // В `v.light` — собственное свечение грани.
                    light: (light & 0xFF).max(v.light & 0xFF) | (light >> 8 & 0xFF).max(v.light >> 8 & 0xFF) << 8,
                    normal,
                    glint_uv: [n.x, n.y],
                    ..*v
                });
            }
        }
        Break(Ok(()))
    })
}
