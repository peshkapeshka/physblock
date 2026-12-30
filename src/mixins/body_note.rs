fn physblock_body_note(game: &mut Game<'_>, pos: BlockPos, state: BlockStateId) -> std::ops::ControlFlow<()> {
    let at = [f64::from(pos.x) + 0.5, f64::from(pos.y) + 1.2, f64::from(pos.z) + 0.5];
    let Some((at, _)) = mod_physblock::client::shown_point(at, [0.0; 3]) else { return std::ops::ControlFlow::Continue(()) };
    // Скорость по x у этой частицы — цвет ноты: с телом она не поворачивается.
    let note = game.pack.assets.registry.state(state).and_then(|s| s.properties.get("note")?.parse::<f64>().ok()).unwrap_or(0.0);
    game.particles.add(&ParticleOptions::simple(ParticleType::Note), at, [note / 24.0, 0.0, 0.0]);
    std::ops::ControlFlow::Break(())
}
