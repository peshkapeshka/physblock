fn physblock_carry(game: &mut Game<'_>) {
    // Сломанный клиентом блок тела (предсказание): крошка сразу, как у ванильного
    // `addDestroyBlockEffect` — 4×4×4 частицы со спрайтом частиц блока.
    for fx in mod_physblock::client::take_break_fx() {
        use horizon_client::particles::{ParticleOptions, ParticleType};
        let data = fx.plot.and_then(|p| match game.world.block_entities.get(&(p[0], p[1], p[2])) {
            Some(horizon_client::containers::BlockEntity::Mod(entity)) => Some(&entity.nbt),
            _ => None,
        });
        let state = mod_physblock::client::crumbs(&fx.state, data).map_or(fx.state, Into::into);
        let c = fx.at;
        let Some(id) = horizon_client::block_sprites::parse_state(&game.pack.assets.registry, &state) else { continue };
        // Спрайт и оттенок выбирает игра, как у блока в мире: у моделей модов часто нет текстуры
        // `particle`, а мод может подменить крошку своим хуком.
        let Some((sprite, tint)) = game.debris_material(id, c.map(|x| x.floor() as i32), None) else { continue };
        let options = ParticleOptions::block(ParticleType::Block, sprite, tint);
        for i in 0..64 {
            let d = [((i & 3) as f64 + 0.5) / 4.0, (((i >> 2) & 3) as f64 + 0.5) / 4.0, (((i >> 4) & 3) as f64 + 0.5) / 4.0];
            let p = [c[0] - 0.5 + d[0], c[1] - 0.5 + d[1], c[2] - 0.5 + d[2]];
            game.particles.add(&options, p, [d[0] - 0.5, d[1] - 0.5, d[2] - 0.5]);
        }
    }
    if game.riding.is_some() {
        // Advance interpolation without treating the passenger as a walking player.
        let _ = mod_physblock::client::carry([0.;3], [0.;3], false, true);
        mod_physblock::client::seat_turn(game.yaw as f64);
        let rest = mod_physblock::client::begin_turn();
        if rest != [0.0; 2] {
            game.yaw += rest[0] as f32;
            game.pitch = (game.pitch + rest[1] as f32).clamp(-90.0, 90.0);
        }
        return;
    }
    if let Some(p) = game.player.as_mut() {
        // Водолазные ботинки Create (`DivingBootsItem.accelerateDescentUnderwater`).
        let boots = mod_physblock::diving::player_pre(&mod_physblock::diving::PlayerPre {
            velocity: [p.velocity.x, p.velocity.y, p.velocity.z],
            on_ground: p.ground.on_ground,
            vertical_collision: p.collision.vertical,
            jumping: p.jumping,
            in_water: p.fluids.was_touching_water,
            eye_in_water: p.fluids.was_eye_in_water,
            in_lava: p.is_in_lava(),
            swimming: p.pose == crate::pose::Pose::Swimming,
            flying: p.flying,
            input: p.applied_input,
            shift: p.shift_key_down,
        });
        // `HeavyBootsOnPlayerMixin`: в ботинках `isUnderWater` ложно — в воде бег гаснет
        // (мелководье), и плыть нельзя.
        if mod_physblock::diving::heavy_boots() && p.fluids.was_touching_water && !p.flying {
            p.sprinting = false;
            if p.swimming {
                p.swimming = false;
                let _ = p.set_pose(crate::pose::Pose::Standing);
            }
        }
        if let Some((v, on_ground)) = boots {
            p.velocity = horizon_core::geometry::Vec3::new(v[0], v[1], v[2]);
            p.ground.on_ground = on_ground;
        }
        let moved = mod_physblock::client::carry(
            [p.position.x, p.position.y, p.position.z],
            [p.velocity.x, p.velocity.y, p.velocity.z],
            p.ground.on_ground,
            p.flying,
        );
        if let Some(n) = moved {
            p.position = horizon_core::geometry::Vec3::new(n[0], n[1], n[2]);
        }
        if mod_physblock::client::following() {
            p.fall_distance = 0.0;
        }
        // Сошёл с движущегося тела — летит дальше с его ходом.
        if let Some(i) = mod_physblock::client::inherit_pre() {
            p.velocity = horizon_core::geometry::Vec3::new(p.velocity.x + i[0], p.velocity.y + i[1], p.velocity.z + i[2]);
        }
        // Ремни и вентиляторы Create.
        if !p.spectator {
            let input = p.applied_input[0] != 0.0 || p.applied_input[1] != 0.0;
            let half = p.dimensions.width as f64 * 0.5;
            let height = p.dimensions.height as f64;
            if let Some((pos, vel, on_belt)) = mod_physblock::mech::player_pre(
                [p.position.x, p.position.y, p.position.z],
                [p.velocity.x, p.velocity.y, p.velocity.z],
                half,
                height,
                p.shift_key_down,
                p.flying,
                input,
            ) {
                let d = [pos[0] - p.position.x, pos[1] - p.position.y, pos[2] - p.position.z];
                if d != [0.0, 0.0, 0.0] {
                    mod_physblock::client::add_shift(d);
                }
                p.position = horizon_core::geometry::Vec3::new(pos[0], pos[1], pos[2]);
                p.velocity = horizon_core::geometry::Vec3::new(vel[0], vel[1], vel[2]);
                p.fall_distance = 0.0;
                if on_belt {
                    p.ground.on_ground = true;
                }
            }
        }
    }
    // Поворот взгляда переносом — по кадрам (миксин turn_frame); недоделанный остаток — сразу.
    let rest = mod_physblock::client::begin_turn();
    if rest != [0.0; 2] {
        game.yaw += rest[0] as f32;
        game.pitch = (game.pitch + rest[1] as f32).clamp(-90.0, 90.0);
    }
}
