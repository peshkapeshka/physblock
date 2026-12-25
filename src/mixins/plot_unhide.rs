fn physblock_plot_unhide(game: &mut Game<'_>) {
    let hidden = mod_physblock::plot::unhide_chunks();
    let Some(host) = game.lan.as_mut() else { return };
    for (conn, chunks) in hidden {
        if let Some(i) = host.hub.guests.iter().position(|g| g.conn == conn) {
            host.hub.guests.update(i, |g| g.sent_chunks.extend(chunks.iter().copied()));
        }
    }
}
