fn physblock_body_sound(game: &Game<'_>, sound: &mod_api::SoundPlay, after: u32) -> std::ops::ControlFlow<Option<SoundRef>> {
    match mod_physblock::client::shown_sound(sound) {
        Some(moved) => std::ops::ControlFlow::Break(game.play_local_sound(&moved, after)),
        None => std::ops::ControlFlow::Continue(()),
    }
}
