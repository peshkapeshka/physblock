fn physblock_carry_smooth(game: &mut Game<'_>) {
    let d = mod_physblock::client::take_carry_delta();
    if let (Some(anchor), Some(p)) = (game.riding, game.player.as_mut()) {
        let scale = p.dimensions.width / horizon_client::pose::Pose::Standing.dimensions(1.0).width;
        if let Some([from,to]) = mod_physblock::client::rider_samples(anchor, 0.6 * f64::from(scale)) {
            game.previous_position = horizon_core::geometry::Vec3::new(from[0],from[1],from[2]);
            p.position = horizon_core::geometry::Vec3::new(to[0],to[1],to[2]);
        }
        return;
    }
    if d != [0.0, 0.0, 0.0] {
        let p = game.previous_position;
        game.previous_position = horizon_core::geometry::Vec3::new(p.x - d[0], p.y - d[1], p.z - d[2]);
    }
}
