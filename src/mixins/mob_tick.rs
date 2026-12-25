fn physblock_mob_tick(game: &mut Game<'_>) {
    // Мобы у тел: стоящего на теле тело несёт, и он стоит «на земле» (ходит, прыгает).
    let dim = game.dim.id();
    for mob in game.mobs.iter_mut() {
        if mob.removed || !mob.alive() {
            continue;
        }
        let b = mob.bounds();
        let w = b.max(horizon_core::geometry::Axis::X) - b.min(horizon_core::geometry::Axis::X);
        let h = b.max(horizon_core::geometry::Axis::Y) - b.min(horizon_core::geometry::Axis::Y);
        let p = mob.position;
        let Some(fix) = mod_physblock::mobs::mob_pre(dim, mob.id, [p.x, p.y, p.z], [w, h], mob.kind.step_height) else {
            continue;
        };
        if let Some(n) = fix.position {
            mob.position = Vec3::new(n[0], n[1], n[2]);
        }
        if fix.on_body {
            mob.on_ground = true;
            mob.fall_distance = 0.0;
            if mob.velocity.y < 0.0 {
                mob.velocity = Vec3::new(mob.velocity.x, 0.0, mob.velocity.z);
            }
        }
    }
}
