fn physblock_bodies(game: &Game<'_>, camera: glam::DVec3, partial: f64, out: &mut Vec<Vertex>) {
    // Тела physblock рисуются здесь, как block display, но по своим данным: блок за блоком
    // в позе кадра. Display-сущности тел невидимы (view_range 0) и для отрисовки не нужны.
    let bodies = mod_physblock::client::draw_list(partial);
    if bodies.is_empty() {
        return;
    }
    let range = 128.0 * game.view_scale();
    game.mark_entity(out.len(), "minecraft:block_display");
    for b in bodies {
        let lo = glam::DVec3::from_array(b.lo);
        let hi = glam::DVec3::from_array(b.hi);
        // Дальность — до ближайшей точки границ тела, а не до его центра: большой корабль
        // не пропадает, когда его центр далеко.
        let near = camera.clamp(lo, hi);
        let Some(seen) = game.entity_sight(camera, near, range, lo, hi) else {
            continue;
        };
        let q = glam::Quat::from_xyzw(b.rotation[0], b.rotation[1], b.rotation[2], b.rotation[3]);
        let start = out.len();
        for c in &b.cells {
            let id = match mod_physblock::client::cached_state_id(&c.state) {
                Some(id) => BlockStateId(id),
                None => {
                    let Some(id) = horizon_client::block_sprites::parse_state(game.pack.assets.registry, &c.state) else {
                        continue;
                    };
                    mod_physblock::client::cache_state_id(&c.state, id.0);
                    id
                }
            };
            let corner = glam::DVec3::from_array(c.corner);
            let matrix = glam::Mat4::from_translation((corner - camera).as_vec3()) * glam::Mat4::from_quat(q);
            if !matrix.is_finite() {
                continue;
            }
            let center = corner + (q * glam::Vec3::splat(0.5)).as_dvec3();
            let world_light = game.world.light(center.x.floor() as i32, center.y.floor() as i32, center.z.floor() as i32);
            let light = horizon_client::block_entity_render::vertex_light(world_light);
            mod_physblock::client::set_drawing(b.body, c.cell, c.corner);
            let facts = game.res.facts().get(id);
            let name = &*facts.name;
            let real = mod_physblock::client::real_block(b.body, c.cell, name).and_then(|at| {
                match game.world.block_entities.get(&(at[0], at[1], at[2])) {
                    Some(horizon_client::containers::BlockEntity::Mod(entity)) => Some((at, entity)),
                    _ => None,
                }
            });
            if let Some((at, entity)) = real {
                // Настоящая блок-сущность стоит на участке у клиента: её рисует её мод, как в
                // мире, а здесь рисунок поворачивается вместе с телом.
                if facts.render_shape == horizon_client::blocks::RenderShape::Model {
                    mod_physblock::client::set_base_only(true);
                    game.block_model_vertices(id, 42, matrix, light, true, out);
                    mod_physblock::client::set_base_only(false);
                }
                let far = game.view_distances().of(id.0);
                if center.distance_squared(camera) < far * far {
                    let inverse = q.inverse();
                    let eye = (inverse * (camera - corner).as_vec3()).as_dvec3()
                        + glam::DVec3::new(f64::from(at[0]), f64::from(at[1]), f64::from(at[2]));
                    let lights = horizon_client::block_entity_render::diffuse_lights(game.nether_lighting());
                    let mut draw = crate::game::native_block_entity_draw::BlockEntityDraw::posed(
                        partial as f32, game.world.game_time, light, at, glam::Mat4::IDENTITY,
                        (inverse * lights.0, inverse * lights.1), Vec::new(),
                    ).animated(game.animation_time());
                    mod_physblock::client::set_plot_camera(Some(eye.to_array()));
                    game.api_block_entity_submit(at, name, id, entity, &mut draw);
                    mod_physblock::client::set_plot_camera(None);
                    let time = draw.animation();
                    let (drawn, spins) = draw.into_turning();
                    let from = out.len();
                    game.mark_block_entity(from, id.0);
                    crate::game::native_block_entity_draw::place_turning(&drawn, &spins, time, glam::Vec3::ZERO, out);
                    for v in &mut out[from..] {
                        v.pos = matrix.transform_point3(glam::Vec3::from_array(v.pos)).to_array();
                        if v.normal[3] != 0 {
                            let n = q * glam::Vec3::new(f32::from(v.normal[0]), f32::from(v.normal[1]), f32::from(v.normal[2]));
                            v.normal = [
                                n.x.round().clamp(-127.0, 127.0) as i8, n.y.round().clamp(-127.0, 127.0) as i8,
                                n.z.round().clamp(-127.0, 127.0) as i8, v.normal[3],
                            ];
                        }
                    }
                    game.mark_entity(out.len(), "minecraft:block_display");
                }
                mod_physblock::client::end_drawing();
                continue;
            }
            // BlockModelResolver.update: model seed 42 (как у block display).
            game.block_model_vertices(id, 42, matrix, light, true, out);
            if name == "create:blaze_burner" {
                // Add its actor parts after static per-vertex lighting; only
                // the Blaze, not the cage or nearby cells, is full-bright.
                for (asset, local) in mod_physblock::client::mounted_blaze_parts(
                    &c.state, b.body, c.cell, partial, game.animation_time(),
                ) {
                    let Some(model) = game.pack.render.model_catalog.standalone(asset) else { continue };
                    let before = out.len();
                    game.baked_model_vertices(
                        [model], matrix * glam::Mat4::from_cols_array(&local),
                        |_| mod_physblock::client::MOUNTED_BLAZE_LIGHT, true, |_| None, out,
                    );
                    for v in &mut out[before..] {
                        v.normal = horizon_client::mesher::cull_back(v.normal);
                    }
                }
            }
            if name.strip_prefix("minecraft:").is_some_and(has_special_model) {
                let packed = ((((light & 0xFF) / 16) << 4) | (((light >> 8) & 0xFF) / 16)) as u8;
                game.special_block_model(id, matrix, packed, out);
            }
            mod_physblock::client::end_drawing();
        }
        if seen.camera {
            game.lit_entity(start..out.len());
        } else {
            game.ray_only(out, start);
        }
    }
}
