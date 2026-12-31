fn physblock_pick(game: &Game<'_>) -> Option<Hit> {
    if let Some(hit) = game.forced_hit {
        return Some(hit);
    }
    // Клик по чужому блоку тела: цель — его клетка на участке.
    if let Some(hit) = mod_physblock::native_use::click() {
        return Some(Hit { pos: hit.pos, face: hit.face, point: hit.point, inside: false });
    }
    if let Some(hit) = game.crosshair_answer_hit() {
        return hit;
    }
    if let client_targeting::Pick::Fixed(hit) = game.crosshair.block.get() {
        return hit;
    }
    let (origin, dir) = match game.aim() {
        Some(aim) => aim,
        None => return None,
    };
    let reach = game.block_interaction_range();
    let far = reach.max(game.entity_interaction_range());
    let hit = match game.clip_targeting_ray(origin, dir, far) {
        Some(h) => {
            let d = [h.point[0] - origin[0], h.point[1] - origin[1], h.point[2] - origin[2]];
            if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] <= reach * reach { Some(h) } else { None }
        }
        None => None,
    };
    let vanilla = match &hit {
        Some(h) => {
            let d = [h.point[0] - origin[0], h.point[1] - origin[1], h.point[2] - origin[2]];
            Some((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt())
        }
        None => None,
    };
    if mod_physblock::client::pick_blocked(origin, dir, reach, vanilla) {
        None
    } else {
        hit
    }
}
