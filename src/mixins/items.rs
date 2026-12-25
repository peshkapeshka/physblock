fn physblock_items(game: &mut Game<'_>) {
    mod_physblock::client::items_tick_begin();
    for item in game.dropped.iter_mut() {
        if item.no_gravity {
            continue;
        }
        let p = item.position;
        let mut v = [item.velocity.x, item.velocity.y, item.velocity.z];
        let mut changed = false;
        if let Some(n) = mod_physblock::client::item_velocity([p.x, p.y, p.z], v) {
            v = n;
            changed = true;
        }
        // Ремни и вентиляторы Create — как на сервере.
        if let Some(n) = mod_physblock::mech::item_velocity([p.x, p.y, p.z], v) {
            v = n;
            changed = true;
        }
        if changed {
            item.velocity = Vec3::new(v[0], v[1], v[2]);
        }
    }
}
