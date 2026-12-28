fn physblock_body_songs(game: &mut Game<'_>) {
    // Проигрыватель тела играет на участке: песня звучит у тела и едет вместе с ним.
    for (&(x, y, z), song) in &game.jukebox_sounds {
        let at = [f64::from(x) + 0.5, f64::from(y) + 0.5, f64::from(z) + 0.5];
        if let Some((at, _)) = mod_physblock::client::shown_point(at, [0.0; 3]) {
            game.audio.move_mod_sound(song.id, at);
        }
    }
}
