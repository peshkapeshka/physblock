fn physblock_after_move(game: &mut Game<'_>) {
    let before = mod_physblock::client::take_before();
    let skip = game.screen == Screen::Dead
        || game.riding.is_some()
        || game.sleeping.is_some()
        || game.replay.playing();
    if let (Some((before, before_on_ground)), false) = (before, skip) {
        if let Some(player) = game.player.as_mut() {
            if !player.spectator && player.flying {
                let p = player.position;
                let v = player.velocity;
                if let Some(f) = mod_physblock::client::after_move_flying(before, [p.x, p.y, p.z], [v.x, v.y, v.z]) {
                    player.position = horizon_core::geometry::Vec3::new(f.position[0], f.position[1], f.position[2]);
                    player.velocity = horizon_core::geometry::Vec3::new(f.velocity[0], f.velocity[1], f.velocity[2]);
                }
            } else if !player.spectator {
                let max_step = match player.attribute("minecraft:step_height") {
                    Ok(v) => v,
                    Err(_) => 0.6,
                };
                let p = player.position;
                let v = player.velocity;
                let fix = mod_physblock::client::after_move_sneak(
                    before,
                    before_on_ground,
                    [p.x, p.y, p.z],
                    [v.x, v.y, v.z],
                    player.ground.on_ground,
                    max_step as f64,
                    player.shift_key_down,
                );
                let mut wall = false;
                if let Some(f) = fix {
                    wall = (f.velocity[0] == 0.0 && v.x != 0.0) || (f.velocity[2] == 0.0 && v.z != 0.0);
                    player.position = horizon_core::geometry::Vec3::new(f.position[0], f.position[1], f.position[2]);
                    player.velocity = horizon_core::geometry::Vec3::new(f.velocity[0], f.velocity[1], f.velocity[2]);
                    if f.on_ground {
                        player.ground.on_ground = true;
                        player.fall_distance = 0.0;
                    }
                }
                let v = player.velocity;
                if let Some(nv) = mod_physblock::client::inherit_post([v.x, v.y, v.z], before_on_ground, player.ground.on_ground, wall || player.collision.horizontal) {
                    player.velocity = horizon_core::geometry::Vec3::new(nv[0], nv[1], nv[2]);
                }
            }
        }
    }
    // `LavaSwimmingMixin`: незеритовые водолазные ботинки в лаве. Множитель Create ложится
    // сразу после `move`, до гашения лавой (×0.5) и гравитации (−g/4): здесь он применяется
    // к скорости после тика, восстановленной до этой точки.
    if let Some(player) = game.player.as_mut() {
        // Водолазный шлем: дышит из баллона (`setRefillAirAmount(getMaxAirSupply())`).
        if mod_physblock::diving::client_breathes() {
            player.air = 300;
        }
        // Полный незеритовый водолазный комплект: не горит (`NetheriteDivingHandler`).
        if mod_physblock::diving::client_fire_immune() && player.fire_ticks > 0 {
            player.fire_ticks = 0;
        }
        if !player.flying && !player.fluids.was_touching_water && player.is_in_lava() {
            let g = match player.attribute("minecraft:gravity") {
                Ok(v) => v as f64,
                Err(_) => 0.08,
            };
            let v = player.velocity;
            let moved_y = (v.y + g / 4.0) / 0.5;
            if let Some(m) = mod_physblock::diving::lava_multiplier(
                moved_y,
                player.ground.on_ground,
                player.jumping,
                player.is_eye_in_fluid(crate::motion::LAVA),
                player.sprinting,
            ) {
                player.velocity = horizon_core::geometry::Vec3::new(v.x * m[0], (v.y + g / 4.0) * m[1] - g / 4.0, v.z * m[2]);
            }
        }
    }
}
