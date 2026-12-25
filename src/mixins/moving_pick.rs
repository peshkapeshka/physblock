// This helper runs on the original server tick of the authenticated guest.
// A mod intent is not a stack or a plot address. Derive the actual target
// again here; leave vanilla clone hooks, item/BE filtering and inventory sync intact.
fn physblock_moving_pick(game: &mut Game<'_>, conn: u32, hook: mod_api::HookId) {
    if !matches!(hook, mod_api::HookId::PlayerTickPre) { return; }
    use crate::game::api_values::TryIntoApi;
    let Some(epoch) = game.native_lifecycle.epoch() else {
        return;
    };
    // Клик, отклонённый игрой на полпути, не вернул игрока на место — вернуть теперь.
    if let Some(host) = game.lan.as_mut()
        && let Some(gi) = host.hub.guests.iter().position(|g| g.conn == conn)
    {
        let now = host.hub.guests[gi].position;
        if let Some(s) = mod_physblock::native_use::end(gi, || Some(now)) {
            host.hub.guests.update(gi, |g| (g.position, g.yaw, g.pitch) = (s.position, s.yaw, s.pitch));
        }
    }
    let Some(guest) = game.lan.as_ref().and_then(|h| h.hub.guest(conn)) else {
        return;
    };
    let entity = mod_api::EntityRef::new(epoch, guest.entity_id as u32);
    let uuid = guest.uuid;
    
    mod_physblock::native_use::menu_tick(uuid, guest.menu.is_some());
    let pick = mod_physblock::moving_pick::take(uuid, entity);
    let ready = !guest.dead && !guest.spectator() && guest.menu.is_none();
    // Both intents are independent. Never spend a queued edit on a pick or vice versa.
    for _ in 0..mod_physblock::train_mining::EDITS_PER_TICK {
        let Some(edit) = mod_physblock::train_mining::take(uuid, entity) else { break };
        if !ready || edit.expired() {
            mod_physblock::train_mining::finish(game, edit, false);
        } else {
            let captured = physblock_checked_body_ray(game, conn, epoch, edit.intent(), true, edit.view());
            // If a vanilla position/rotation update arrived just after the
            // typed action, also allow the live authenticated camera. Both paths
            // require the same actual nearest cell, permissions and reach.
            let legitimate = captured.or_else(|| edit.view().and_then(|_|
                physblock_checked_body_ray(game, conn, epoch, edit.intent(), true, None)));
            let geometry = legitimate.is_some();
            let accepted = legitimate.is_some_and(|target| mod_physblock::train_mining::confirmed(game, edit, target));
            mod_physblock::train_mining::trace_result(edit,geometry,accepted);
            mod_physblock::train_mining::finish(game, edit, accepted);
        }
    }
    if !ready {
        return;
    }
    physblock_punch(game, conn, uuid);
    let Some(intent) = pick else { return };
    let Some(target) = physblock_checked_body_ray(game, conn, epoch, intent, false, None) else { return };
    game.guest_pick_item(conn, false, target.physical, 0, |g| {
        let p = target.plot;
        if g.dim.key() != intent.level.dimension() || !g.world.loaded(p[0], p[2]) {
            return None;
        }
        let state = g.world.block(p[0], p[1], p[2]);
        if state.try_into_api().ok() != Some(target.state) {
            return None;
        }
        let data = g.creative && intent.data;
        let stack = g.clone_stack(p, data);
        let mut replacement = None;
        g.native_clone_item_stack(
            g.dim.level(),
            horizon_core::position::BlockPos::new(p[0], p[1], p[2]),
            &g.res.facts().get(state).name,
            state,
            data,
            &mut replacement,
        );
        let mut stack = replacement.or(stack)?;
        if data {
            g.add_block_data(p, &mut stack);
        }
        Some(stack)
    });

    /// Удар по чужому блоку тела: его мод решает, забирает ли он удар, — игрок при этом стоит у
    /// блока на участке, как у тела.
    fn physblock_punch(game: &mut Game<'_>, conn: u32, uuid: u128) {
        use mod_physblock::native_use::{Stand, answer_punch, stand_at, take_punch};
        let Some(host) = game.lan.as_mut() else { return };
        let dim = host.hub.config.dimension.to_string();
        let Some(punch) = take_punch(uuid, &dim) else { return };
        let Some(i) = host.hub.guests.iter().position(|g| g.conn == conn) else { return };
        let g = &host.hub.guests[i];
        let old = Stand { position: g.position, yaw: g.yaw, pitch: g.pitch };
        let Some(s) = stand_at(&dim, punch.pos, old, g.eye()) else { return };
        host.hub.guests.update(i, |g| (g.position, g.yaw, g.pitch) = (s.position, s.yaw, s.pitch));
        let taken = game.as_guest(conn, |g| {
            let p = punch.pos;
            let state = g.world.block(p[0], p[1], p[2]);
            let mut canceled = false;
            g.native_left_click_block(p, punch.face, state, &mut canceled);
            canceled
        });
        if let Some(host) = game.lan.as_mut() && host.hub.guests.get(i).is_some_and(|g| g.conn == conn) {
            host.hub.guests.update(i, |g| (g.position, g.yaw, g.pitch) = (old.position, old.yaw, old.pitch));
        }
        answer_punch(uuid, punch, taken == Some(true));
    }

    fn physblock_checked_body_ray(game: &mut Game<'_>, conn: u32, epoch: mod_api::WorldEpoch,
        intent: mod_physblock::moving_pick::Intent, mining: bool, view: Option<(f32,f32)>) -> Option<mod_physblock::moving_pick::Pick> {
        use crate::game::api_values::TryIntoEngine;
        game
            .as_guest(conn, |g| {
                if g.using.is_some()
                    || intent.level.epoch() != epoch
                    || g.dim.key() != intent.level.dimension()
                {
                    return None;
                }
                let eye = g.eye_position()?;
                let old_view = (g.yaw,g.pitch);
                let (yaw,pitch) = view.unwrap_or(old_view);
                let dir = crate::game::pick_view_vector(yaw, pitch);
                let reach = g.reach();
                if !reach.is_finite() || reach <= 0. || eye.iter().chain(&dir).any(|n| !n.is_finite()) {
                    return None;
                }
                let mut wall = g.clip_ray(eye, dir, reach).map(|h| {
                    (0..3)
                        .map(|i| (h.point[i] - eye[i]).powi(2))
                        .sum::<f64>()
                        .sqrt()
                });
                // Entity picking reads the guest camera. Scope the authenticated
                // click-time view to this query and restore it before leaving.
                (g.yaw,g.pitch) = (yaw,pitch);
                let entity_hit = g.pick_entity_hit_at();
                (g.yaw,g.pitch) = old_view;
                if let Some((t, _)) = entity_hit {
                    wall = Some(wall.map_or(t, |v| v.min(t)));
                }
                let target = mod_physblock::moving_pick::resolve(
                    g.dim.id(),
                    intent,
                    eye,
                    dir,
                    reach,
                    wall,
                    |c, limit| {
                        let state: horizon_world::registry::BlockStateId = c.state.try_into_engine(&()).ok()?;
                        // Unready or changed backing cells still occlude, but cannot produce an item.
                        let addr = c.plot.unwrap_or(c.cell);
                        let start = std::array::from_fn(|i| {
                            c.start[i] + (f64::from(addr[i]) - f64::from(c.cell[i]))
                        });
                        let hit = g.clip_declared_outline(state, addr, start, c.dir, limit)?;
                        Some((0..3).map(|i| (hit.point[i] - start[i]) * c.dir[i]).sum())
                    },
                )?;
                if mining {
                    let p = target.physical;
                    if !g.may_interact_at(horizon_core::position::BlockPos::new(p[0],p[1],p[2])) {
                        return None;
                    }
                }
                Some(target)
            })
            .flatten()

    }
}

