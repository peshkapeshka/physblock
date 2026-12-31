fn physblock_cracks(game: &Game<'_>, out: &mut Vec<Vertex>) {
    // Трещины на блоках тел: как ванильные, но на модели блока, повёрнутой с телом.
    let cracks = mod_physblock::look::cracks();
    if cracks.is_empty() {
        return;
    }
    let transparent = game.renderer.as_ref().is_some_and(|r| r.translucent_cracks_transparent());
    for c in cracks {
        let Some(state) = horizon_client::block_sprites::parse_state(&game.pack.assets.registry, &c.state) else {
            continue;
        };
        let rect = |name: String| game.gui.atlas.sprites.get(&name).map(|r| [r.u0, r.v0, r.u1 - r.u0, r.v1 - r.v0]);
        let Some(solid) = rect(format!("block/destroy_stage_{}", c.stage)) else {
            continue;
        };
        let translucent = if transparent { rect(format!("block/destroy_oit_stage_{}", c.stage)).unwrap_or(solid) } else { solid };
        let stage = horizon_client::breaking::CrackSprite { solid, translucent };
        let start = out.len();
        if game.res.facts().get(state).render_shape == horizon_client::blocks::RenderShape::Model {
            if let Ok(models) = game.pack.render.model_catalog.collect_seeded(state, 42) {
                let see_through = models.iter().any(|(_, model)| model.faces.iter().any(|f| f.translucent));
                for (_, model) in models {
                    horizon_client::breaking::geometry(model, glam::Vec3::ZERO, see_through, stage, out);
                }
            }
        } else if game.res.block_entity_render().renders(state.0) {
            let scene = horizon_client::block_entity_render::Scene {
                camera: glam::DVec3::ZERO,
                spyglass_outline: false,
                orientation: glam::Quat::IDENTITY,
                anim: &|_, _| horizon_client::block_entity_render::BlockAnim::default(),
                texts: None,
                partial: 0.0,
                game_time: game.world.game_time,
                max_y: game.world.shape.max_y() - 1,
                world: &game.world,
                sprites: &game.gui.atlas.sprites,
                emissive: &game.gui.atlas.emissive,
                translucent_sprites: &game.gui.atlas.translucent,
                atlas_revision: game.gui.atlas.revision,
                nether: game.nether_lighting(),
                lid: &|_: [i32; 3]| 0.0,
                sign: &|_| None,
                sign_revision: None,
                banner: &|_, _| {},
                skull: &|_| None,
                glyph: &|c| game.gui.atlas.glyph_cell(c),
                glyphs: (game.gui.atlas.font.epoch(), horizon_client::lang::generation()),
                font: Some(&game.gui.atlas.font),
                dynamic_visible: None,
                submission: None,
                simple_from: 0,
            };
            game.res.block_entity_render().render_state(&scene, state.0, glam::Mat4::IDENTITY, 0xff, out);
            horizon_client::breaking::entity_geometry(&mut out[start..], glam::Vec3::ZERO, stage);
        }
        let rot = glam::Quat::from_xyzw(c.rotation[0], c.rotation[1], c.rotation[2], c.rotation[3]);
        let corner = glam::Vec3::from_array(c.corner);
        for v in &mut out[start..] {
            v.pos = (corner + rot * glam::Vec3::from_array(v.pos)).to_array();
        }
    }
}
