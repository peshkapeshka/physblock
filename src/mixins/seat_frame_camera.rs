fn physblock_seat_frame_camera(vanilla: Option<[f64;3]>, game: &Game<'_>) -> Option<[f64;3]> {
    // This expression runs only for the local player, before the usual eye-height,
    // orbit and camera-obstruction handling. Do not take over carts or studio replay.
    if vanilla.is_some() || game.replay.playing() { return vanilla; }
    let p = game.player.as_ref()?;
    let scale = p.dimensions.width / horizon_client::pose::Pose::Standing.dimensions(1.0).width;
    mod_physblock::client::seated_render_feet(game.riding?, 0.6 * f64::from(scale), game.frame_world_partial_tick())
}
