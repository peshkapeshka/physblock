fn physblock_guest_use(game: &mut Game<'_>, gi: usize, hit: &Hit) {
    // Клик игрока по блоку на участке тела: на время клика он стоит у этого блока так же, как
    // у тела в мире, — игра и моды проверяют расстояние и взгляд.
    use mod_physblock::native_use::{Stand, begin, end, opened, stand_at};
    let epoch = game.native_lifecycle.epoch();
    let Some(host) = game.lan.as_mut() else { return };
    let dim = host.hub.config.dimension.to_string();
    // Прошлый клик игра могла отклонить на полпути.
    let now = host.hub.guests[gi].position;
    if let Some(s) = end(gi, || Some(now)) {
        host.hub.guests.update(gi, |g| (g.position, g.yaw, g.pitch) = (s.position, s.yaw, s.pitch));
    }
    let context = &host.hub.loop_context;
    let g = &host.hub.guests[gi];
    let old = Stand { position: g.position, yaw: g.yaw, pitch: g.pitch };
    let Some(new) = stand_at(&dim, hit.pos, old, g.eye()) else { return };
    let (uuid, id) = (g.uuid, g.entity_id as u32);
    let inside = (0..3).all(|k| (hit.point[k] - f64::from(hit.pos[k]) - 0.5).abs() < 1.0000001);
    let near = host.hub.guests.update(gi, |g| {
        (g.position, g.yaw, g.pitch) = (new.position, new.yaw, new.pitch);
        let near = inside && g.may_reach_block(context, hit.pos);
        if !near {
            (g.position, g.yaw, g.pitch) = (old.position, old.yaw, old.pitch);
        }
        near
    });
    // Слишком далеко: игра сама откажет игроку, стоящему на своём месте.
    if !near {
        return;
    }
    if let Some(epoch) = epoch {
        opened(uuid, mod_api::EntityRef::new(epoch, id), &dim, hit.pos);
    }
    // A seat on a moving structure teleports its player all the time. The game refuses clicks while
    // a teleport is not accepted yet, so nothing could be used from the seat of a flying plane.
    // The reach is checked above.
    host.hub.guests.update(gi, |g| g.use_on_waiting = Some(false));
    begin(gi, old, new, hit.pos, hit.face);
}
