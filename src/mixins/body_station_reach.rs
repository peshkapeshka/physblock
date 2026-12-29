fn physblock_body_station_reach(game: &Game<'_>, g: &horizon_client::lan::guest::Guest, gs: &GuestStation) -> std::ops::ControlFlow<bool> {
    // Камнерез, точило и другие станции на участке тела — как верстак.
    let [x, y, z] = gs.pos;
    match mod_physblock::plot::menu_in_reach(gs.pos, g.eye()) {
        Some(near) => std::ops::ControlFlow::Break(near && StationKind::from_block(&game.res.facts().get(game.world.block(x, y, z)).name) == Some(gs.kind)),
        None => std::ops::ControlFlow::Continue(()),
    }
}
