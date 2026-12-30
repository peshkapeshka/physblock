fn physblock_body_song_start(game: &mut Game<'_>, pos: [i32; 3], song: &Song, out: ()) {
    // Звук, начатый на участке, слишком далеко и не запускается вовсе: начать его у тела.
    let at = pos.map(|v| f64::from(v) + 0.5);
    let Some((at, _)) = mod_physblock::client::shown_point(at, [0.0; 3]) else { return };
    game.stop_sound(pos);
    // Обычную песню игра с места не двигает, а звук мода — каждый тик. Громкость 4, как у `forJukeboxSong`.
    let sound = mod_api::SoundPlay::at(&song.sound, mod_api::SoundSource::Records, at).with_volume(4.0);
    // Без `capture`: гостям песня уходит своим событием.
    let capture = game.audio.capture.take();
    let id = game.audio.play_mod_sound(&sound, 0);
    game.audio.capture = capture;
    game.jukebox_sounds.insert((pos[0], pos[1], pos[2]), PlayingSong { id, ticks_left: song.length_ticks.saturating_add(20) });
}
