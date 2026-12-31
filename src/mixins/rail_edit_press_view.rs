fn physblock_rail_edit_press_view(game: &mut Game<'_>) {
    // The action and this rotation use the same live camera/player/ordered
    // connection. No hit coordinates, position or synthetic aim are accepted.
    if !game.creative || game.spectator() || game.hand_input.clicks.miss_time > 0 || game.hands_busy()
        || !game.controls_camera() || !mod_physblock::local_rail_edit_aim(game) { return; }
    let Some(p) = game.player.as_ref() else { return };
    let flags = u8::from(p.ground.on_ground) | (u8::from(p.collision.horizontal) << 1);
    game.send(S::MovePlayerRot(play::MovePlayerRot { yaw: game.yaw, pitch: game.pitch, flags }));
}
