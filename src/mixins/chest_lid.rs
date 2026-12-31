fn physblock_special_block_model(game: &Game<'_>, state: BlockStateId, m: glam::Mat4, light: u8, out: &mut Vec<Vertex>) {
    // Сундук тела (display): крышка раскрыта, как у сундука на участке.
    let center = m.transform_point3(glam::Vec3::splat(0.5));
    let lid = mod_physblock::look::lid_at([center.x, center.y, center.z]);
    // Как и остальные блоки тела (kin_display): по позе клиента в этом кадре.
    let (camera, partial) = mod_physblock::look::camera();
    let world = [center.x as f64 + camera[0], center.y as f64 + camera[1], center.z as f64 + camera[2]];
    let m = match mod_physblock::client::body_block_frame(world, partial as f64) {
        Some((nc, nq)) => {
            let (_, qd, _) = m.to_scale_rotation_translation();
            let nq = glam::Quat::from_xyzw(nq[0] as f32, nq[1] as f32, nq[2] as f32, nq[3] as f32);
            let to = glam::Vec3::new((nc[0] - camera[0]) as f32, (nc[1] - camera[1]) as f32, (nc[2] - camera[2]) as f32);
            glam::Mat4::from_translation(to) * glam::Mat4::from_quat(nq * qd.inverse()) * glam::Mat4::from_translation(-center) * m
        }
        None => m,
    };
    let scene = horizon_client::block_entity_render::Scene {
        camera: glam::DVec3::ZERO,
        spyglass_outline: game.camera_type.is_first_person() && game.scoping(),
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
        lid: &|_: [i32; 3]| lid,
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
    let render = game.res.block_entity_render();
    if lid > 0.0 {
        // `render_state` always draws a chest shut; at a place in the world the lid is asked for. Nothing
        // stands below the world, so no neighbour is taken for the other half.
        render.render_block(&scene, [0, -10_000, 0], state.0, m, light, out);
    } else {
        render.render_state(&scene, state.0, m, light, out);
    }
}
