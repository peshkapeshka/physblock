fn physblock_body_sent_particles(game: &mut Game<'_>) {
    // Частицы, которые сервер шлёт от блока на участке, — у тела.
    for q in &mut game.creatures.lan_particles {
        if let Some((at, dir)) = mod_physblock::plot::shown_particles(q.at, q.spread, q.count) {
            q.at = at;
            q.spread = dir;
        }
    }
}
