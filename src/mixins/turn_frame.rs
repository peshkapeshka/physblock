fn physblock_turn_frame(game: &mut Game<'_>) {
    let d = mod_physblock::client::frame_turn(game.frame_ticks as f64);
    if d != [0.0; 2] {
        game.yaw += d[0] as f32;
        game.pitch = (game.pitch + d[1] as f32).clamp(-90.0, 90.0);
    }
}
