fn physblock_free_curve_outline(
    game: &Game<'_>,
    view: &mod_api::WorldRenderView,
    draw: &mut horizon_client::world_geometry::WorldGeometry,
) {
    if game.ui.hide_gui
        || game.mode == horizon_client::command::args::GameMode::Spectator
        || game.spectated_camera_snapshot().is_some()
        || game.sleeping.is_some()
        || game.riding.is_some()
        || game.shows_panorama()
    {
        return;
    }
    let Some(player) = game.player.as_ref() else {
        return;
    };
    let t = f64::from(view.partial_tick.clamp(0., 1.));
    let prev = game.previous_position;
    let cur = player.position;
    // Interpolate the actual local player's eyes, not the displaced render
    // camera or an external/debug camera in third person.
    let eye = [
        prev.x + (cur.x - prev.x) * t,
        prev.y + (cur.y - prev.y) * t + f64::from(player.dimensions.eye_height),
        prev.z + (cur.z - prev.z) * t,
    ];
    let dir = crate::game::pick_view_vector(game.yaw, game.pitch);
    let width = game.renderer.as_ref().map_or(1920, |r| r.config.width);
    let lines = mod_physblock::create_outlines::free_curve_cursor(
        game,
        eye,
        dir,
        game.reach(),
        horizon_client::gfx::outline_width(width),
    );
    if !lines.is_empty() && !game.entity_targeted() {
        let _ = draw.lines(&lines);
    }
}
