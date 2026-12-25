fn physblock_body_particle(game: &mut Game<'_>, options: &horizon_client::particles::ParticleOptions, at: [f64; 3], velocity: [f64; 3]) -> std::ops::ControlFlow<bool> {
    // Частица блока тела родилась на участке: показать её у тела.
    match mod_physblock::client::shown_point(at, velocity) {
        Some((at, velocity)) => std::ops::ControlFlow::Break(game.add_particle(options, at, velocity)),
        None => std::ops::ControlFlow::Continue(()),
    }
}
