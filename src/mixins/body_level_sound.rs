fn physblock_body_level_sound(game: &mut Game<'_>, sound: &LevelSound<'_>) -> std::ops::ControlFlow<()> {
    match mod_physblock::client::shown_point(sound.at, [0.0; 3]) {
        Some((at, _)) => {
            game.play_client_local_sound(LevelSound { name: sound.name, at, volume: sound.volume, pitch: sound.pitch, source: sound.source, emitter: sound.emitter });
            std::ops::ControlFlow::Break(())
        }
        None => std::ops::ControlFlow::Continue(()),
    }
}
