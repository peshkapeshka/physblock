fn physblock_menu_click(game: &mut Game<'_>, conn: u32) {
    let moved = game.lan.as_mut().and_then(|host| {
        // Меню блока на участке тела: на время клика глаза игрока переносятся на участок
        // (так же, как он стоит у тела в мире), иначе игра считает блок слишком далёким.
        host.hub.guests.iter().position(|g| g.conn == conn).and_then(|i| {
            let g = &host.hub.guests[i];
            let k = match g.menu.as_ref()?.slots {
                horizon_client::lan::menu::Slots::Block(k) => k,
                horizon_client::lan::menu::Slots::Double(k, _) => k,
                _ => return None,
            };
            let eye = g.eye();
            let to = mod_physblock::plot::menu_eye([k.0, k.1, k.2], eye)?;
            let old = g.position;
            let d = [to[0] - eye[0], to[1] - eye[1], to[2] - eye[2]];
            host.hub.guests.update(i, |g| g.position = [old[0] + d[0], old[1] + d[1], old[2] + d[2]]);
            Some((i, old))
        })
    });
    mod_physblock::plot::begin_menu_click(moved);
}
