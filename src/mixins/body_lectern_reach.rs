fn physblock_body_lectern_reach(game: &Game<'_>, g: &horizon_client::lan::guest::Guest, key: (i32, i32, i32)) -> std::ops::ControlFlow<bool> {
    // Кафедра на участке тела: книга открыта, пока она на месте и игрок рядом с самим телом.
    match mod_physblock::plot::menu_in_reach([key.0, key.1, key.2], g.eye()) {
        Some(near) => std::ops::ControlFlow::Break(near && matches!(game.world.block_entities.get(&key), Some(BlockEntity::Lectern(l)) if l.book.is_some())),
        None => std::ops::ControlFlow::Continue(()),
    }
}
