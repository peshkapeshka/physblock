fn physblock_container_menu_valid(game: &Game<'_>, g: &horizon_client::lan::guest::Guest) -> bool {
    let Some(host) = game.lan.as_ref() else {
        return true;
    };
    let Some(m) = g.menu.as_ref() else {
        return true;
    };
    // Блок на участке тела: меню держится, пока игрок рядом с самим телом в мире.
    let at = match m.slots {
        horizon_client::lan::menu::Slots::Block(k) => Some(k),
        horizon_client::lan::menu::Slots::Double(k, _) => Some(k),
        _ => m.pos,
    };
    if let Some(k) = at {
        if let Some(near) = mod_physblock::plot::menu_in_reach([k.0, k.1, k.2], g.eye()) {
            return near && m.slots.valid(&game.world);
        }
    }
    m.slots.valid(&game.world)
        && m.still_valid(&host.hub.loop_context, &game.world, g)
        && !game.ender_chest_missing(m)
        && !m.pos.is_some_and(|k| {
            k.1 == crate::game::minecarts::CART_KEY_Y && !game.chest_vehicle_still_valid(k.2, g)
        })
}
