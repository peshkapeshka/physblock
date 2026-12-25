fn physblock_player_seen_at(game: &Game<'_>, entity: mod_api::EntityRef) -> std::ops::ControlFlow<Option<[f64; 3]>> {
    // Другой мод проверяет, рядом ли игрок с блоком тела, чьё меню у того открыто.
    match mod_physblock::native_use::seen_position(entity, || game.entity_position(entity)) {
        Some(at) => std::ops::ControlFlow::Break(Some(at)),
        None => std::ops::ControlFlow::Continue(()),
    }
}
