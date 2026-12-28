fn physblock_body_song_start(game: &mut Game<'_>, pos: [i32; 3], song: &Song, out: ()) {
    // Звук, начатый на участке, слишком далеко и не запускается вовсе: начать его у тела.
    let at = pos.map(|v| f64::from(v) + 0.5);
    let Some((at, _)) = mod_physblock::client::shown_point(at, [0.0; 3]) else { return };
    game.stop_sound(pos);
    let id = game.audio.play_jukebox_song(&song.sound, at.map(|v| v.floor() as i32));
    game.audio.move_mod_sound(id, at);
    game.jukebox_sounds.insert((pos[0], pos[1], pos[2]), PlayingSong { id, ticks_left: song.length_ticks.saturating_add(20) });
}
