fn physblock_menu_restore(out: (Vec<ItemStack>, Option<horizon_client::lan::containers::ObservedClick>,), game: &mut Game<'_>, conn: u32) -> (Vec<ItemStack>, Option<horizon_client::lan::containers::ObservedClick>,) {
    if let (Some((i, old)), Some(host)) = (mod_physblock::plot::end_menu_click(), game.lan.as_mut()) {
        if host.hub.guests.get(i).is_some_and(|g| g.conn == conn) {
            host.hub.guests.update(i, |g| g.position = old);
        }
    }
    out
}
