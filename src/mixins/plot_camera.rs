fn physblock_plot_camera(game: &Game<'_>) -> std::ops::ControlFlow<Option<mod_api::Camera>> {
    // Блок-сущность тела рисует себя на участке: камера для неё — там же, где для тела в мире.
    match mod_physblock::client::plot_camera() {
        Some(at) => std::ops::ControlFlow::Break(game.native_camera_frame.clone().map(|mut c| {
            c.position = at;
            c
        })),
        None => std::ops::ControlFlow::Continue(()),
    }
}
