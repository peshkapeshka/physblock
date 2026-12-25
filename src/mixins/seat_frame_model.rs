fn physblock_seat_frame_model(camera: glam::DVec3, game: &Game<'_>) -> glam::DVec3 {
    // Доля тика этого кадра: её запомнила вставка `frame`.
    let world_alpha = f64::from(mod_physblock::look::camera().1);
    if game.replay.playing() { return camera; }
    // A player standing on a deck is NOT a vanilla passenger. This branch applies
    // exclusively to ordinary F5. Preserve first-person, free/spectated cameras, actual
    // walking/jump/replay, rendering off the deck, and the seated path unchanged.
    if game.riding.is_none() {
        if game.camera_type.is_first_person() || game.spectated_camera_snapshot().is_some() { return camera; }
        let Some(p) = game.player.as_ref() else { return camera; };
        if !p.ground.on_ground || p.flying { return camera; }
        let (a, b) = (game.previous_position, p.position);
        return match mod_physblock::client::standing_model_camera_delta(
            [a.x,a.y,a.z], [b.x,b.y,b.z], game.own_player_alpha(), world_alpha) {
            Some(delta) => camera + glam::DVec3::from_array(delta),
            None => camera,
        };
    }
    let (Some(id), Some(p)) = (game.riding, game.player.as_ref()) else { return camera; };
    let scale = p.dimensions.width / horizon_client::pose::Pose::Standing.dimensions(1.0).width;
    let Some(feet) = mod_physblock::client::seated_render_feet(id, 0.6 * f64::from(scale), world_alpha) else { return camera; };
    let linear = game.previous_position.lerp(p.position, game.own_player_alpha());
    // All body, held item, clothing and shadow vertices use this camera-relative origin.
    // Cancel only vanilla's feet interpolation; keep its ordinary poses and free look.
    camera + (glam::DVec3::new(linear.x, linear.y, linear.z) - glam::DVec3::from_array(feet))
}
