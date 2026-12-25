// Measure walking relative to the deck. Preserve world positions for rendering.
fn physblock_walk_world(game: &mut Game<'_>) {
    if game.riding.is_some() { return; }
    let d = mod_physblock::client::pose_delta_for_animation();
    if d == [0.;3] { return; }
    let prev = game.previous_position;
    game.previous_position = horizon_core::geometry::Vec3::new(prev.x - d[0], prev.y - d[1], prev.z - d[2]);
    if let Some(model) = game.player_model.as_mut() {
        let prev = model.previous;
        model.previous = horizon_core::geometry::Vec3::new(prev.x - d[0], prev.y - d[1], prev.z - d[2]);
    }
}
